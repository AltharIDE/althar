import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { basename, dirname, join } from 'node:path'

import { Ids, newId, type ProjectId } from '@althar/domain'
import type { Ledger } from '@althar/persistence-sqlite'
import { removeFully } from '@althar/provider-adapters'
import { Clock, Context, Duration, Effect, Layer, Option, Schema } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import type { Accounts } from '../agents/accounts/accounts'
import { Background } from '../kit/background/background'
import { touchTask } from '../store/threads/cards'
import type { Agents, RuntimeConfig } from '../store/instance/config'
import { Connectivity } from '../connections/connectivity'
import type { Connections } from '../connections/connections'
import type { Installs } from '../agents/installs/installs'
import type { Limits } from '../agents/accounts/limits'
import type { ModelFacts } from '../agents/models/modelFacts'
import type { Models as ModelsService } from '../agents/models/models'
import type { PlanUsage } from '../agents/accounts/planUsage'
import type { SignIns } from '../agents/accounts/signIns'
import { usableModels } from '../agents/models/usableModels'
import { envelope } from '../store/records/envelope'
import { commitTree, git, treeOf } from '../kit/git/git'
import { scratchOf } from '../workspace/worktrees/firstWrite'
import { FollowUps, type SessionEnd, type TurnEnd } from '../store/records/followUps'
import { Instance } from '../store/instance/instance'
import { makeKeyedLock } from '../kit/background/keyedLock'
import { timestamp } from '../store/records/records'
import { Sessions } from '../sessions/sessions'
import { addItem } from '../store/threads/threads'
import { ToolServer } from '../agents/tools/toolServer'
import { defineTool } from '../store/tools/toolDefinition'
import { ToolRefused } from '../kit/errors/toolErrors'
import { modelNamer } from '../sessions/briefs/coordinatorNews'
import { refusalWords } from '../store/tools/toolRefusal'
import { fromWorker } from '../workspace/workers/workerPush'

/*
 * Helpers (ADR-087, as "a task is a conversation plus parts" amends it). A
 * task's lead hands one of its changes to a helper, on any agent and model,
 * to work on in the background while the person keeps talking to the lead.
 * The helper works in that change's worktree, the only one writing there
 * until it reports, so its commits are on the change's branch when it's done
 * and nothing needs bringing back. It pushes nothing: the change ships with
 * Ship, after its review.
 *
 * A helper has a session of its own, in a step thread of the task's
 * (`helper:` and its id), briefed with what the lead asked, whole. Its last
 * message, once its turn ends and it is done, is its result: kept on its
 * thread and as a file in the lead's scratch folder, then queued to the lead
 * as quiet news, never the person's word, starting a lead that stopped. A
 * lead waiting on its helpers isn't missing its report (Runs' watch), and
 * finish_step waits for them. Four of a task's at once, fifty in its life,
 * one level deep: a helper starts none, and asks the person nothing.
 *
 * One done is kept, its session and its copy, until its task settles, so its
 * lead can ask it more (`ask_helper`, DEV-225): it is at work again, in the
 * same conversation where its agent is still there, and its answer comes
 * back as its result did. Once its task settles it is let go (`letGo`), as
 * one stopped or that couldn't go on is at its end.
 */

type Models = Agents | ModelsService | ModelFacts | SignIns | Installs | Limits | Accounts | PlanUsage
type Store =
  | SqlClient.SqlClient
  | Instance
  | Sessions
  | Ledger
  | SecureRandom.SecureRandom
  | FollowUps
  | ToolServer
  | Connectivity
  | Models
  | RuntimeConfig
  | Connections

/** How many of a task's helpers may be at work or waiting for a place (four at work at once: workflow/busy/busy.ts), and in its life. */
export const HELPERS_AT_WORK_OR_WAITING = 10
export const HELPERS_IN_A_LIFE = 50
/** How long a helper may work, from its start or from when it was last asked; then it is stopped and its lead told (ADR-087). */
export const HELPER_HOUR = Duration.hours(1)
/**
 * How long a done helper's agent is kept idle, as an idle coordinator's is (sessions/sessions.ts); then its session ends,
 * and an ask starts it again from its thread so far. The helper is kept all the same, its copy too, until its task settles.
 */
export const KEPT_IDLE = Duration.minutes(30)
/** How often its hour is looked at. */
const HOUR_EVERY = Duration.seconds(30)
/** How much of a helper's result its lead's turn carries; the rest is in the file. */
const RESULT_WORDS = 8000
/** Why a helper failed whose lead heard it in start_helper's answer, not as news. */
const NOT_STARTED = 'Its agent couldn’t start.'
/** Why a helper failed whose agent went before it was done. */
const AGENT_WENT = 'Its agent stopped before it was done.'
/** How a lead goes on where a helper can't be asked more. */
const START_ANOTHER = 'start a new one with start_helper, its brief saying what it needs of what that one found'

/** Where a helper's result is kept whole, in its lead's scratch folder: its first, then each answer it was asked for. */
const resultFile = (id: string, asks: number) => `${id}${asks === 0 ? '' : `-${asks + 1}`}.md`

/** The task's helpers at work or waiting for a place, as many as may be: why no more starts, nor is asked. */
const atTheMost = (atWork: ReadonlyArray<{ readonly name: string }>) =>
  `${HELPERS_AT_WORK_OR_WAITING} helpers are at work or waiting for a place already (${atWork.map((one) => `"${one.name}"`).join(', ')}): wait for a result, or stop one with stop_helper.`

/** A helper's end told to its lead (`tell`): what is left to do once its lock is let go (`hear`). */
interface Told {
  readonly taskId: string
  /** Its lead's thread; none where its task has none. */
  readonly lead: string | undefined
  /** The id of the command its lead was told with, by which its news is found. */
  readonly once: string
  /** Whether its lead is started to hear it, where it stopped: not for a helper whose agent went. */
  readonly wakes: boolean
}

export interface HelperRow {
  readonly id: string
  readonly name: string
  readonly threadId: string
  readonly agentId: string
  readonly model: string | null
  readonly state: string
}

export class Helpers extends Context.Service<
  Helpers,
  {
    /** Starts a helper on one of the task's changes, the first unless named: what the lead is told, or why not. */
    start(input: {
      readonly taskId: string
      readonly name: string
      readonly brief: string
      readonly agentId: string
      readonly model: string | null
      readonly modelName: string
      readonly effort?: string
      readonly change?: string | null
      /** In a copy of its own of the change's worktree, not in it (ADR-087, task 6). */
      readonly inCopy?: boolean
      /** In a copy, what it changes is kept as a commit for its lead to bring in. */
      readonly writes?: boolean
    }): Effect.Effect<string, unknown>
    /**
     * Stops one of the task's helpers, by its name or id, or lets one done go: by its lead, which knows why; by the person,
     * said in the thread.
     */
    stop(input: { readonly taskId: string; readonly helper: string; readonly by: 'lead' | 'person' }): Effect.Effect<string, unknown>
    /** Asks one of the task's helpers that is done more, by its name or id: what its lead is told, or why not. */
    ask(input: { readonly taskId: string; readonly helper: string; readonly message: string }): Effect.Effect<string, unknown>
    /** The task's helpers at work. */
    working(taskId: string): Effect.Effect<ReadonlyArray<HelperRow>, unknown>
    /** Looks at each helper's hour now, as Althar does every 30 seconds: one past it is stopped, and its lead told. */
    readonly lookAtHours: Effect.Effect<void, unknown>
  }
>()('@althar/runtime/Helpers') {
  static readonly layer: Layer.Layer<Helpers, never, Store> = Layer.effect(
    Helpers,
    Effect.gen(function* () {
      const context = yield* Effect.context<Store>()
      const provide = <A, E>(effect: Effect.Effect<A, E, Store>) => Effect.provideContext(effect, context)
      const instance = yield* Instance
      const sessions = yield* Sessions
      const followUps = yield* FollowUps
      const scope = yield* Effect.scope
      const toolServer = yield* ToolServer
      // A failing service is tried again after each of a step's pauses (ADR-060): 15 s, 1 min, 4 min.
      const pauses = (yield* Connectivity).pauses
      // Only work present as this service starts can belong to the previous runtime. A new helper may still be starting
      // when the delayed recovery runs, so the cohort is captured before callers can create one.
      const leftOver = yield* provide(
        Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ id: string }>`SELECT id FROM helpers WHERE state = 'working'`),
      ).pipe(Effect.orDie)

      const working = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql<HelperRow>`
            SELECT id, name, thread_id, agent_id, model, state FROM helpers WHERE task_id = ${taskId} AND state = 'working'
            ORDER BY started_at`
        })

      const start: Helpers['Service']['start'] = (input) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const name = input.name.trim().slice(0, 60) || 'Helper'
            const brief = input.brief.trim()
            if (brief === '') return 'Give the helper its brief: what to do, whole. It reads nothing of your conversation.'
            const atWork = yield* working(input.taskId)
            if (atWork.length >= HELPERS_AT_WORK_OR_WAITING) return atTheMost(atWork)
            const [life] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM helpers WHERE task_id = ${input.taskId}`
            if ((life?.n ?? 0) >= HELPERS_IN_A_LIFE)
              return `This task has had ${HELPERS_IN_A_LIFE} helpers, its most: do the rest yourself, or tell the person.`
            // The change it is handed: the one named, else the task's first.
            const [folder] = yield* sql<{ id: string; projectId: ProjectId; name: string | null; path: string }>`
              SELECT id, project_id, name, path FROM folders
              WHERE task_id = ${input.taskId} AND device_id = ${instance.deviceId} AND access = 'write' AND state = 'ready'
                AND reviewing IS NULL AND (${input.change ?? null} IS NULL AND name IS NULL OR lower(name) = lower(${input.change ?? ''}))
              ORDER BY created_at LIMIT 1`
            if (folder === undefined)
              return input.change == null
                ? 'This task has no worktree to hand a helper: take one with add_part first.'
                : `This task has no change "${input.change}" here: start_change starts one.`
            const changeWords = folder.name === null ? 'the task’s change' : `“${folder.name}”`
            const copied = input.inCopy === true || input.writes === true
            // The only one writing there until it reports; one in a copy of its own writes beside it.
            const [busy] = copied
              ? []
              : yield* sql<{ name: string }>`
                  SELECT name FROM helpers WHERE folder_id = ${folder.id} AND state = 'working' AND copy_path IS NULL LIMIT 1`
            if (busy !== undefined)
              return `Helper "${busy.name}" works on ${changeWords} already: hand this one another change, or wait for it.`
            const [run] = yield* sql<{ executionId: string }>`
              SELECT e.id AS execution_id FROM runs r JOIN workflow_executions e ON e.run_id = r.id
              WHERE r.task_id = ${input.taskId} ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1`
            if (run === undefined) return 'This task has never run, so it has nothing to hand a helper yet.'
            const id = `hlp_${(yield* newId(Ids.thread)).slice(4)}`
            const threadId = yield* newId(Ids.thread)
            // Its copy: the change's worktree as it stands, untracked files too, checked out apart. On a worker, the change is
            // its branch as the worker pushes it now, which the workspace's copy then has.
            if (copied) {
              const unpushed = yield* fromWorker(input.taskId)
              if (unpushed !== null) return `Althar couldn't copy ${changeWords} for the helper: ${refusalWords(unpushed)}`
            }
            const made = copied ? yield* Effect.exit(copyFor(folder.path, id)) : undefined
            if (made !== undefined && made._tag === 'Failure')
              return `Althar couldn't make a copy of ${changeWords} for the helper. Try again, or hand it the change itself.`
            const copy = made?._tag === 'Success' ? made.value : undefined
            const at = yield* timestamp
            yield* sql.withTransaction(
              Effect.gen(function* () {
                yield* sql`INSERT INTO threads ${sql.insert({
                  id: threadId,
                  projectId: folder.projectId,
                  kind: 'step',
                  taskId: input.taskId,
                  executionId: run.executionId,
                  nodeKey: `helper:${id.slice(-12)}`,
                  createdAt: at,
                })}`
                yield* sql`INSERT INTO helpers ${sql.insert({
                  id,
                  taskId: input.taskId,
                  projectId: folder.projectId,
                  threadId,
                  folderId: folder.id,
                  name,
                  brief,
                  agentId: input.agentId,
                  model: input.model,
                  state: 'working',
                  startedAt: at,
                  ...(copy === undefined ? {} : { copyPath: copy.path, snapshot: copy.commit, writes: input.writes === true ? 1 : 0 }),
                })}`
              }),
            )
            const lead = yield* leadThreadOf(input.taskId)
            if (lead !== undefined)
              yield* addItem({ projectId: folder.projectId, threadId: lead }, 'notice', {
                source: 'runtime',
                severity: 'info',
                title: `Helper · ${name}, ${copy === undefined ? 'on' : 'in a copy of'} ${changeWords} (${input.modelName}).`,
                description: null,
                // A row of the work's own, opening in place to what the helper does.
                step: {
                  kind: 'helper',
                  name,
                  branch: `${copy === undefined ? 'on' : 'in a copy of'} ${changeWords}, ${input.modelName}`,
                  toward: null,
                  thread: threadId,
                },
              })
            const started = yield* Effect.exit(
              Effect.gen(function* () {
                yield* sessions.start({
                  threadId,
                  agentId: input.agentId,
                  ...(input.model === null ? {} : { model: input.model }),
                  ...(input.effort === undefined ? {} : { effort: input.effort }),
                })
                yield* sessions.send({
                  envelope: yield* envelope('thread.send', { threadId }),
                  threadId,
                  body: 'Begin with what you were asked.',
                  origin: 'system',
                  quiet: true,
                })
              }),
            )
            yield* touchTask(input.taskId)
            if (started._tag === 'Failure') {
              yield* ended(id, 'failed', NOT_STARTED)
              return `Helper "${name}" couldn't start on ${input.modelName}: its agent didn't start. Start it again on another model, as you judge.`
            }
            if (copy !== undefined)
              return `Started "${name}" on ${input.modelName}, in a copy of its own of ${changeWords} as it stands now: ${input.writes === true ? 'what it changes there is kept as a commit, which its result names for you to bring in' : 'what it changes there is thrown away'}. Its result comes to you as a new turn when it ends. Don't wait or poll for it, and don't say what it will find: carry on, or end your turn.`
            return `Started "${name}" on ${input.modelName}, in the worktree of ${changeWords}. Its result comes to you as a new turn when it ends. Don't wait or poll for it, don't write in that worktree meanwhile, and don't say what it will find: carry on with work it doesn't touch, or end your turn.`
          }),
        )

      const leadThreadOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [lead] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
          return lead?.id
        })

      /** A task's lead's thread, with the worktree in whose scratch folder its helpers' results are kept whole. */
      const leadOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [lead] = yield* sql<{ id: string; path: string | null }>`
            SELECT t.id, (SELECT w.path FROM folders w WHERE w.task_id = t.task_id AND w.access = 'write' AND w.state = 'ready'
              ORDER BY w.created_at LIMIT 1) AS path
            FROM threads t WHERE t.task_id = ${taskId} AND t.kind = 'task'`
          return lead
        })

      /* Deliveries of a helper's result, one at a time by helper, and what else moves one done: an ask, its letting go. */
      const delivering = makeKeyedLock()

      /**
       * A helper's end, kept: done with its result, stopped, or failed, and why. One done is kept, its copy with it, until its
       * task settles, so its lead can ask it more; any other end lets it go at once, its copy where it had one.
       */
      const ended = (id: string, state: 'done' | 'stopped' | 'failed', result: string | null) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          // Its copy goes first: what reads it as ended finds nothing of it left.
          if (state !== 'done') yield* dropCopy(id)
          const at = yield* timestamp
          const changed = yield* sql<{ id: string }>`UPDATE helpers SET state = ${state}, result = ${result}, ended_at = ${at},
            let_go_at = ${state === 'done' ? null : at} WHERE id = ${id} AND state = 'working' RETURNING id`
          return changed.length > 0
        })

      /**
       * An ask its helper couldn't answer (`ask`), as its first run couldn't go on: it is done again, as it was before it was
       * asked, its copy kept, to be asked again, and why is kept for its lead to hear (`tell`). False for one never asked,
       * whose first run is all it has done: that one fails (`ended`).
       */
      const unanswered = (id: string, why: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const changed = yield* sql<{ id: string }>`UPDATE helpers SET state = 'done', ended_at = ${yield* timestamp}, unanswered = ${why}
            WHERE id = ${id} AND state = 'working' AND asks > 0 RETURNING id`
          return changed.length > 0
        })

      /**
       * What a done helper's agent left running, stopped, as its session's end would stop it: kept to be asked more, it keeps
       * its session, but nothing of its work outlives its turn, as a dev server it started would until its task settles.
       */
      const leftRunningGoes = (threadId: string) =>
        Effect.gen(function* () {
          const running = yield* sessions.running(threadId)
          if (Option.isNone(running)) return
          for (const left of running.value.background) yield* sessions.stopBackground(threadId, left.id).pipe(Effect.ignore)
        })

      /**
       * A helper that is done let go, once its task settles or its lead lets it go (`stop`): its session ends, its copy goes,
       * and it can't be asked any more. Its session and its copy go first, as an end's do: what reads it as let go finds
       * nothing of it left. Safe twice: one let go already, or asked meanwhile, is left as it is. Whether it was let go.
       */
      const letGo = (helper: { readonly id: string; readonly threadId: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [kept] = yield* sql<{ id: string }>`
            SELECT id FROM helpers WHERE id = ${helper.id} AND state = 'done' AND let_go_at IS NULL`
          if (kept === undefined) return false
          yield* sessions.stop(helper.threadId).pipe(Effect.ignore)
          yield* dropCopy(helper.id)
          yield* sql`UPDATE helpers SET let_go_at = ${yield* timestamp} WHERE id = ${helper.id} AND state = 'done' AND let_go_at IS NULL`
          return true
        }).pipe((going) => delivering.withLock(helper.id, going))

      /**
       * A helper's copy (ADR-087, task 6): its change's worktree as it stands, untracked files included, committed as a
       * snapshot and checked out apart, under `<project>/.helpers/<task>/<helper>/<repository>`.
       */
      const copyFor = (worktree: string, id: string) =>
        Effect.gen(function* () {
          const tree = yield* treeOf(worktree)
          const head = yield* git(worktree, 'rev-parse', 'HEAD')
          const commit = yield* commitTree(worktree, tree, head, 'What a helper starts from')
          const task = dirname(worktree)
          const path = join(dirname(task), '.helpers', basename(task), id, basename(worktree))
          yield* git(worktree, 'worktree', 'add', '--detach', path, commit)
          return { path, commit }
        })

      /** Removes a helper's copy, where it had one: what it changed there that wasn't kept goes with it. */
      const dropCopy = (id: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ copyPath: string | null; worktree: string | null }>`
            SELECT h.copy_path, w.path AS worktree FROM helpers h LEFT JOIN folders w ON w.id = h.folder_id WHERE h.id = ${id}`
          if (row?.copyPath == null) return
          const path = row.copyPath
          yield* git(row.worktree ?? path, 'worktree', 'remove', '--force', path).pipe(Effect.ignore)
          yield* removeFully(dirname(path)).pipe(Effect.ignore)
        })

      /**
       * A writing helper's work, kept (ADR-087, task 6): what it changed in its copy committed on its snapshot, and kept on
       * `refs/althar/helpers/<task>/<helper>`, never pushed, for its lead to bring in. Undefined where it changed nothing.
       */
      const keepWork = (helper: { readonly id: string; readonly name: string; readonly taskId: string }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ copyPath: string | null; snapshot: string | null; writes: number; keptRef: string | null }>`
            SELECT copy_path, snapshot, writes, kept_ref FROM helpers WHERE id = ${helper.id}`
          if (row?.copyPath == null || row.snapshot === null || row.writes !== 1) return undefined
          const copy = row.copyPath
          // Asked more after it kept work, what is new is what came after that.
          const from = row.keptRef === null ? row.snapshot : yield* git(copy, 'rev-parse', row.keptRef)
          yield* git(copy, 'add', '-A')
          const staged = yield* git(copy, 'status', '--porcelain')
          if (staged.trim() !== '')
            yield* git(copy, '-c', 'user.name=Althar', '-c', 'user.email=althar@localhost', 'commit', '-q', '-m', `Helper “${helper.name}”`)
          const head = yield* git(copy, 'rev-parse', 'HEAD')
          if (head === from) return undefined
          const ref = `refs/althar/helpers/${helper.taskId}/${helper.id}`
          yield* git(copy, 'update-ref', ref, head)
          yield* sql`UPDATE helpers SET kept_ref = ${ref} WHERE id = ${helper.id}`
          return { ref, head, from }
        }).pipe(Effect.orElseSucceed(() => undefined))

      /**
       * A helper's turn ended, and it is done: its last message is its result, kept on its thread and as a file in the lead's
       * scratch folder, then told to the lead (`tell`). Brought once: two of its turns' ends, or one given again after a
       * restart, may each have waited for it to be done; the one that marks it done tells its lead, and one after it finds it
       * done already, or asked again since (`asks`), at work on what is not its turn's to answer. What it left running stops
       * as it is done (`leftRunningGoes`).
       */
      const deliver = (helper: HelperRow & { readonly taskId: string; readonly projectId: ProjectId; readonly asks: number }) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [still] = yield* sql<{ state: string; asks: number; askedAt: string | null }>`
            SELECT state, asks, asked_at FROM helpers WHERE id = ${helper.id}`
          if (still?.state !== 'working' || still.asks !== helper.asks) return
          // Asked more, its answer is what it said since: never what it said before, where it said nothing new.
          const [said] = yield* sql<{ content: string }>`
            SELECT content FROM thread_items WHERE thread_id = ${helper.threadId} AND kind = 'agent_message'
              AND (${still.askedAt} IS NULL OR created_at >= ${still.askedAt})
            ORDER BY sequence DESC LIMIT 1`
          const spoken = said === undefined ? undefined : (JSON.parse(said.content) as { text?: unknown }).text
          const text = typeof spoken === 'string' ? spoken : ''
          const said_ = text.trim() === '' ? '(It said nothing.)' : text.trim()
          // A writing helper's work, kept for its lead: named, with how to bring it in.
          const kept = yield* keepWork(helper)
          const result =
            kept === undefined
              ? said_
              : `${said_}\n\nIts work is kept as commit ${kept.head.slice(0, 12)} (${kept.ref}), never pushed. Bring it into your worktree with \`git cherry-pick --no-commit ${kept.from.slice(0, 12)}..${kept.head.slice(0, 12)}\`, settling any conflict as you do with main, then commit it as yours.`
          // Kept whole before it is told: a restart, a compaction or a handover can read it again.
          const lead = yield* leadOf(helper.taskId)
          if (lead?.path != null) {
            const folder = join(scratchOf(lead.path), 'helpers')
            const path = join(folder, resultFile(helper.id, still.asks))
            yield* Effect.sync(() => {
              mkdirSync(folder, { recursive: true })
              writeFileSync(path, `# ${helper.name}\n\n${result}\n`)
            }).pipe(Effect.ignore)
          }
          if (!(yield* ended(helper.id, 'done', result))) return undefined
          const told = yield* tell(helper.id)
          yield* leftRunningGoes(helper.threadId)
          return told
        }).pipe((delivery) => delivering.withLock(helper.id, delivery), Effect.flatMap(hear))

      /** The models a helper's lead may use now to start another, by name, as many as its news names. */
      const usableNow = (projectId: string | undefined) =>
        Effect.map(usableModels(projectId).pipe(Effect.orElseSucceed(() => [])), (usable) => usable.map((model) => model.name).slice(0, 12))

      /**
       * The command a helper's end is told by, from how it ended. Each answer it was asked for is a message of its own, as is
       * each it couldn't give: its first end's is as it always was.
       */
      const newsOf = (helper: {
        readonly id: string
        readonly state: string
        readonly asks: number
        readonly unanswered: string | null
      }) => {
        const asked = helper.asks === 0 ? '' : `\u0000${helper.asks}`
        const how = helper.state === 'done' && helper.unanswered !== null ? 'unanswered' : helper.state
        return `cmd_${createHash('sha256').update(`helper ${how}\u0000${helper.id}${asked}`).digest('hex').slice(0, 32)}`
      }

      /**
       * A helper's end told to its lead as quiet news, from what was kept of it (`ended`): its result, or why it couldn't go
       * on with the models the lead may use now to start another, either of which starts a lead that stopped; or that its
       * agent went, which doesn't. An ask it couldn't answer is told as such (`unanswered`): it is kept, to be asked again.
       * Then the session of one that couldn't go on, or answer, ends; one done keeps its own, to be asked more, until its task
       * settles (`letGo`). Told once: told again, it is the same message, by the helper, how it ended and how
       * many times it was asked, as Situations tells a lead what the person answered. So what follows from its end, given
       * again after a restart that came between its being kept and its being told (`heard`), tells it then; one told already
       * says nothing, and starts a lead only where its news waits still (`hear`). Stopped, it is its stopper's to say; not
       * started, start_helper's. The models it names are worked out before it is kept failed where they can be
       * (`failedForGood`), as reading them may take seconds.
       */
      const tell = (id: string, models?: ReadonlyArray<string>) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [helper] = yield* sql<
            HelperRow & { result: string | null; taskId: string; projectId: ProjectId; asks: number; unanswered: string | null }
          >`
            SELECT id, name, thread_id, agent_id, model, state, result, task_id, project_id, asks, unanswered FROM helpers WHERE id = ${id}`
          if (helper === undefined || (helper.state !== 'done' && helper.state !== 'failed') || helper.result === NOT_STARTED) return
          const who = `Helper "${helper.name}" (${helper.model ?? helper.agentId})`
          // Why it couldn't go on, or answer what it was asked; none where it is done with its result or answer.
          const why = helper.state === 'failed' ? helper.result : helper.unanswered
          const went = why === AGENT_WENT
          const once = newsOf(helper)
          const lead = yield* leadOf(helper.taskId)
          const telling = Effect.gen(function* () {
            if (lead === undefined) return
            let body: string
            if (helper.state === 'done' && why !== null) {
              const others = went ? [] : (models ?? (yield* usableNow(helper.projectId)))
              body = `${who} couldn't answer what you asked: ${went ? 'its agent went.' : why} It is kept as it was before you asked, and ask_helper asks it again, its agent starting again from its thread so far.${went ? '' : ` ${others.length === 0 ? 'No model can be used now.' : `The models you can use now: ${others.join(', ')}; start_helper starts another on one of them, as you judge, or do it yourself.`}`}`
            } else if (helper.state === 'done') {
              const result = helper.result ?? ''
              const words = result.split(/\s+/)
              const carried = words.length > RESULT_WORDS ? `${words.slice(0, RESULT_WORDS).join(' ')} …` : result
              const file = lead.path === null ? null : join(scratchOf(lead.path), 'helpers', resultFile(helper.id, helper.asks))
              body = `${who} ${helper.asks === 0 ? 'ended' : 'answered what you asked'}. What it said, which is its own and not the person's:\n\n${carried}${file === null ? '' : `\n\n(Kept whole in ${file}.)`}\n\nIt is kept until this task settles: ask_helper asks it more.`
            } else if (went)
              body = `${who} stopped before it was done: its agent went. Start it again, on this or another model, as you judge.`
            else {
              const others = models ?? (yield* usableNow(helper.projectId))
              body = `${who} couldn't go on: ${helper.result ?? ''} ${others.length === 0 ? 'No model can be used now.' : `The models you can use now: ${others.join(', ')}. Start it again on one of them with start_helper, as you judge, or do it yourself.`}`
            }
            yield* sessions.send({
              envelope: yield* envelope('thread.send', { threadId: lead.id }, once, instance.systemId),
              threadId: lead.id,
              body,
              origin: 'news',
              quiet: true,
            })
          })
          // The session of one that couldn't go on, or answer, ends once its lead is told, as ending takes seconds: a quit
          // meanwhile leaves nothing untold. However the telling went: one that failed leaves no agent at work past its end, and
          // one asked again starts its agent again from its thread. One whose agent went has none, and one done keeps its own,
          // to be asked more.
          yield* went || (helper.state === 'done' && why === null)
            ? telling
            : telling.pipe(Effect.ensuring(sessions.stop(helper.threadId).pipe(Effect.ignore)))
          const told: Told = { taskId: helper.taskId, lead: lead?.id, once, wakes: !went }
          return told
        })

      /**
       * Once a helper's lead is told (`tell`), and the helper's lock let go: its lead started to hear it where its news waits
       * still, and its card moved. One at work hears it after its turn; one that heard it already, or whose task settled,
       * isn't started (ADR-068). Out of the lock, so a lead slow to start holds back no other end of the helper's, nor its hour.
       */
      const hear = (told: Told | undefined) =>
        Effect.gen(function* () {
          if (told === undefined) return
          const sql = yield* SqlClient.SqlClient
          if (told.lead !== undefined && told.wakes) {
            const [waits] = yield* sql<{
              one: number
            }>`SELECT 1 AS one FROM user_inputs WHERE command_id = ${told.once} AND state = 'queued'`
            if (waits !== undefined && Option.isNone(yield* sessions.running(told.lead)) && !(yield* settled(told.taskId)))
              yield* sessions.startLast(told.lead).pipe(Effect.ignore)
          }
          yield* touchTask(told.taskId)
        })

      /** Tries a helper's failing service again, by turn: how many times it has, kept for this run of Althar. */
      const tries = new Map<string, number>()

      /**
       * A helper that can't go on, told to its lead at once (`tell`), with the models it may use now to start another: worked
       * out first, as reading them may take seconds, so what comes between its being kept failed and its being told is short.
       * One asked more is kept, its ask unanswered (`unanswered`), to be asked again.
       */
      const failedForGood = (helper: { readonly id: string }, why: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [row] = yield* sql<{ projectId: string }>`SELECT project_id FROM helpers WHERE id = ${helper.id}`
          const models = yield* usableNow(row?.projectId)
          const told = yield* delivering.withLock(
            helper.id,
            Effect.gen(function* () {
              return (yield* unanswered(helper.id, why)) || (yield* ended(helper.id, 'failed', why))
                ? yield* tell(helper.id, models)
                : undefined
            }),
          )
          yield* hear(told)
        })

      /** A helper's turn failed: its service tried again after each pause, then its lead hears with the models it may use. */
      const turnFailed = (
        helper: HelperRow & { readonly taskId: string; readonly projectId: ProjectId },
        errorClass: string | undefined,
        failure: string | undefined,
      ) =>
        Effect.gen(function* () {
          const tried = tries.get(helper.id) ?? 0
          const again = errorClass === 'transient' || errorClass === 'session_lost' || errorClass === undefined
          const pause = pauses[tried]
          if (!again || pause === undefined) {
            tries.delete(helper.id)
            const why =
              errorClass === 'usage_limit'
                ? `${helper.model ?? helper.agentId} is out of usage.`
                : `${helper.model ?? helper.agentId} kept failing${failure === undefined ? '' : ` (${failure})`}, tried ${tried === 0 ? 'once' : `${tried + 1} times`}.`
            return yield* failedForGood(helper, why)
          }
          tries.set(helper.id, tried + 1)
          yield* addItem({ projectId: helper.projectId, threadId: helper.threadId }, 'notice', {
            source: 'runtime',
            severity: 'warning',
            title: `Its service didn’t answer: trying again in ${Duration.format(pause)}.`,
          })
          yield* Effect.forkDetach(
            Effect.andThen(
              Effect.sleep(pause),
              provide(
                Effect.gen(function* () {
                  const sql = yield* SqlClient.SqlClient
                  const [still] = yield* sql<{ state: string }>`SELECT state FROM helpers WHERE id = ${helper.id}`
                  if (still?.state !== 'working') return
                  if (Option.isNone(yield* sessions.running(helper.threadId)))
                    yield* sessions.startLast(helper.threadId).pipe(Effect.ignore)
                  yield* sessions.send({
                    envelope: yield* envelope('thread.send', { threadId: helper.threadId }),
                    threadId: helper.threadId,
                    body: 'Your last turn failed on the service. Carry on with what you were asked, from where it stands.',
                    origin: 'system',
                    quiet: true,
                  })
                  // This pause's retry is intentional: queued system words alone do not resume a failed delivery.
                  yield* sessions.wake(helper.threadId)
                }),
              ),
            ).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not try a helper again', cause))),
          )
        })

      /**
       * A helper's turn ended, or its session went. After a restart, one at work is carried on as Althar starts (`carryOn`),
       * so of a turn's end an earlier launch didn't follow only its result goes to its lead: safe twice, as a helper's result
       * goes once, as it stops being at work; and of a session's end, nothing. One no longer at work may have ended in the
       * earlier launch, which stopped before its lead was told: told now, once (`tell`). One done whose session ends once its
       * task settled, as settling stops every agent of it, is let go with it (`letGo`).
       */
      const heard = (event: TurnEnd | SessionEnd, afterRestart: boolean) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [helper] = yield* sql<HelperRow & { taskId: string; projectId: ProjectId; asks: number }>`
            SELECT id, name, thread_id, agent_id, model, state, task_id, project_id, asks FROM helpers WHERE thread_id = ${event.threadId}`
          if (helper === undefined) return
          // Told on a fiber of its own, so a lead slow to start holds back none of what this launch's helpers' ends wait for.
          if (helper.state !== 'working') {
            if (afterRestart)
              yield* followUps.later('Helpers.tell', provide(Effect.flatMap(delivering.withLock(helper.id, tell(helper.id)), hear)), scope)
            if (event._tag === 'SessionEnded' && helper.state === 'done' && (yield* settled(helper.taskId))) yield* letGo(helper)
            return
          }
          if (event._tag === 'SessionEnded' && afterRestart) return
          if (event._tag === 'SessionEnded') {
            // Gone before it was done: the lead hears, and starts it again as it judges, or, where it was asked more, asks again.
            yield* Effect.sleep(Duration.millis(200))
            const [still] = yield* sql<{ state: string }>`SELECT state FROM helpers WHERE id = ${helper.id}`
            if (still?.state !== 'working') return
            // Its task settled, which stops everything of it: it stops with it, and its lead isn't woken (ADR-068).
            if (yield* settled(helper.taskId)) return yield* ended(helper.id, 'stopped', 'Its task settled.')
            if ((yield* unanswered(helper.id, AGENT_WENT)) || (yield* ended(helper.id, 'failed', AGENT_WENT)))
              yield* hear(yield* delivering.withLock(helper.id, tell(helper.id)))
            return
          }
          // A turn that failed on its service is tried again, then its lead hears; one stopped is the stopper's to say.
          if (event.state === 'failed') {
            if (!afterRestart) yield* turnFailed(helper, event.errorClass, event.failure)
            return
          }
          if (event.state === 'interrupted') return
          tries.delete(helper.id)
          // Done once nothing of its own is still at work.
          yield* followUps.later(
            'Helpers.deliver',
            Effect.andThen(sessions.untilIdle(helper.threadId, Duration.minutes(2)), provide(deliver(helper))).pipe(
              Effect.catchCause((cause) => Effect.logWarning('Could not bring a helper’s result to its lead', cause)),
            ),
            scope,
          )
        })

      /** Whether a task is settled: what stops everything of it, its helpers too. */
      const settled = (taskId: string) =>
        Effect.map(
          SqlClient.SqlClient.pipe(
            Effect.flatMap((sql) => sql<{ settledAt: string | null }>`SELECT settled_at FROM tasks WHERE id = ${taskId}`),
          ),
          ([task]) => task?.settledAt != null,
        )

      /**
       * A helper past its hour, from its start or from when it was last asked, is stopped, and its lead told: what it said is
       * on its thread, and nothing more comes. One done whose task settled, or whose project was removed, which settles none
       * of its tasks, is let go, where settling didn't let it go already; one done whose agent has been idle past its while
       * (`KEPT_IDLE`) has its session end, and is kept.
       */
      const overTime = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const finished = yield* sql<{ id: string; threadId: string }>`
          SELECT h.id, h.thread_id FROM helpers h JOIN tasks k ON k.id = h.task_id JOIN projects p ON p.id = h.project_id
          WHERE h.state = 'done' AND h.let_go_at IS NULL AND (k.settled_at IS NOT NULL OR p.archived_at IS NOT NULL)`
        for (const one of finished) yield* letGo(one)
        const now = yield* Clock.currentTimeMillis
        // Its agent idle past its while goes, as an idle coordinator's does: what it is asked next starts it again.
        const idle = yield* sql<{ threadId: string }>`
          SELECT thread_id FROM helpers WHERE state = 'done' AND let_go_at IS NULL
            AND ended_at <= ${new Date(now - Duration.toMillis(KEPT_IDLE)).toISOString()}`
        for (const one of idle) {
          const running = yield* sessions.running(one.threadId)
          if (Option.isSome(running) && !running.value.turnRunning) yield* sessions.retireIdle(one.threadId, running.value.sessionId)
        }
        // A writing helper's kept commit goes once its task settles: nothing is left to bring it into (ADR-087, task 6).
        const kept = yield* sql<{ id: string; keptRef: string; path: string | null }>`
          SELECT h.id, h.kept_ref, coalesce(
              (SELECT l.path FROM folders w JOIN repository_locations l ON l.binding_id = w.binding_id WHERE w.id = h.folder_id LIMIT 1),
              (SELECT w.path FROM folders w WHERE w.id = h.folder_id)) AS path
          FROM helpers h JOIN tasks k ON k.id = h.task_id WHERE h.kept_ref IS NOT NULL AND k.settled_at IS NOT NULL`
        for (const one of kept) {
          if (one.path !== null) yield* git(one.path, 'update-ref', '-d', one.keptRef).pipe(Effect.ignore)
          yield* sql`UPDATE helpers SET kept_ref = NULL WHERE id = ${one.id}`
        }
        const before = new Date(now - Duration.toMillis(HELPER_HOUR)).toISOString()
        const late = yield* sql<HelperRow & { taskId: string }>`
          SELECT id, name, thread_id, agent_id, model, state, task_id FROM helpers
          WHERE state = 'working' AND coalesce(asked_at, started_at) <= ${before}`
        for (const helper of late)
          yield* failedForGood(helper, 'it worked for its hour, its most, and was stopped. What it said is on its thread.')
      })
      /**
       * An end kept whose telling failed is told now, within its hour: its lead may wait on nothing else. One told already has
       * its message, so it isn't told again.
       */
      const tellUntold = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const since = new Date((yield* Clock.currentTimeMillis) - Duration.toMillis(HELPER_HOUR)).toISOString()
        const over = yield* sql<{ id: string; state: string; asks: number; unanswered: string | null }>`
          SELECT h.id, h.state, h.asks, h.unanswered FROM helpers h JOIN tasks k ON k.id = h.task_id JOIN projects p ON p.id = h.project_id
          WHERE (h.state = 'failed' OR (h.state = 'done' AND h.let_go_at IS NULL)) AND h.result IS NOT ${NOT_STARTED}
            AND h.ended_at >= ${since} AND k.settled_at IS NULL AND p.archived_at IS NULL`
        for (const helper of over) {
          const [told] = yield* sql<{ one: number }>`SELECT 1 AS one FROM user_inputs WHERE command_id = ${newsOf(helper)}`
          if (told === undefined) yield* hear(yield* delivering.withLock(helper.id, tell(helper.id)))
        }
      })
      const background = yield* Background
      yield* background.every(
        'Helpers.hours',
        HOUR_EVERY,
        provide(Effect.andThen(overTime, tellUntold)).pipe(
          Effect.catchCause((cause) => Effect.logWarning('Could not look at helpers’ hours', cause)),
        ),
        { first: 'now' },
      )

      /**
       * After a restart, a helper that was at work carries on: its agent started again on its thread, told to go on from where
       * it stands. One that can't start is its lead's to hear of, as a failure.
       */
      const carryOn = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        for (const { id } of leftOver) {
          const [helper] = yield* sql<HelperRow & { taskId: string }>`
            SELECT id, name, thread_id, agent_id, model, state, task_id FROM helpers WHERE id = ${id} AND state = 'working'`
          if (helper === undefined) continue
          if (yield* settled(helper.taskId)) {
            yield* ended(helper.id, 'stopped', 'Its task settled.')
            continue
          }
          if (Option.isSome(yield* sessions.running(helper.threadId))) continue
          const started = yield* sessions.startLast(helper.threadId).pipe(Effect.orElseSucceed(() => false))
          // The person may have stopped it while its agent was starting: no continuation or failure revives it.
          const [still] = yield* sql<{ state: string }>`SELECT state FROM helpers WHERE id = ${helper.id}`
          if (still?.state !== 'working' || (yield* settled(helper.taskId))) {
            if (started) yield* sessions.stop(helper.threadId).pipe(Effect.ignore)
            if (still?.state === 'working') yield* ended(helper.id, 'stopped', 'Its task settled.')
            continue
          }
          if (!started) {
            yield* failedForGood(helper, 'Althar restarted, and its agent couldn’t start again.')
            continue
          }
          yield* sessions.send({
            envelope: yield* envelope('thread.send', { threadId: helper.threadId }),
            threadId: helper.threadId,
            body: 'Althar restarted while you worked. Carry on with what you were asked, from where it stands.',
            origin: 'system',
            quiet: true,
          })
        }
      })
      yield* Effect.forkScoped(
        provide(Effect.delay(carryOn, Duration.seconds(2))).pipe(
          Effect.catchCause((cause) => Effect.logWarning('Could not carry helpers on after a restart', cause)),
        ),
      )

      // A helper's turn's end, and its session's, as what follows from them (store/records/followUps.ts), in the order they came.
      yield* followUps.after('Helpers.afterEnd', ['TurnEnded', 'SessionEnded'], (ended, { afterRestart }) =>
        provide(heard(ended, afterRestart)),
      )

      // A helper reads and works in its folder; it ships nothing, asks nothing and starts no helpers: it may call only what is
      // defined for it (`inHelper`). Its lead's report waits for its helpers: finish_step is refused while one works, naming each.
      yield* toolServer.guard('lead', (tool, access) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const [helper] = yield* sql<{ name: string }>`SELECT name FROM helpers WHERE thread_id = ${access.threadId}`
            if (helper !== undefined)
              return tool.inHelper === true
                ? null
                : `You are a helper: ${tool.name} isn't yours. Do what you were asked in your folder, and end your turn with your result.`
            if (tool.name !== 'finish_step' || access.taskId === null) return null
            const atWork = yield* working(access.taskId)
            return atWork.length === 0
              ? null
              : `Your helpers are still at work: ${atWork.map((one) => `"${one.name}"`).join(', ')}. Their results come as new turns; wait for them, or stop them with stop_helper, then call finish_step.`
          }),
        ).pipe(Effect.orElseSucceed(() => null)),
      )

      const stop: Helpers['Service']['stop'] = (input) =>
        provide(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            // One at work, else one done and kept to be asked more, which is let go, with all it keeps.
            const [helper] = yield* sql<HelperRow & { projectId: ProjectId }>`
              SELECT id, name, thread_id, agent_id, model, state, project_id FROM helpers
              WHERE task_id = ${input.taskId} AND (state = 'working' OR state = 'done' AND let_go_at IS NULL)
                AND (id = ${input.helper} OR lower(name) = lower(${input.helper}))
              ORDER BY state = 'working' DESC, started_at DESC LIMIT 1`
            if (helper === undefined) return `No helper "${input.helper}" is at work on this task, or kept to be asked more.`
            // Asked meanwhile, it is at work, and stopped as one is.
            const letGone = helper.state === 'done' && (yield* letGo(helper))
            if (!letGone) {
              yield* ended(helper.id, 'stopped', null)
              yield* sessions.stop(helper.threadId).pipe(Effect.ignore)
            }
            const lead = yield* leadThreadOf(input.taskId)
            if (lead !== undefined && input.by === 'person')
              yield* addItem({ projectId: helper.projectId, threadId: lead }, 'notice', {
                source: 'runtime',
                severity: 'info',
                title: `You stopped helper “${helper.name}”: what it had said stays on its thread.`,
              })
            yield* touchTask(input.taskId)
            return letGone
              ? `Let "${helper.name}" go: its agent and its copy are gone, and it can't be asked more. What it said stays on its thread.`
              : `Stopped "${helper.name}". Nothing of it comes back.`
          }),
        )

      /* Asks of a task's helpers, one at a time by task: each finds its places and worktrees as the one before left them. */
      const asking = makeKeyedLock()

      /**
       * Asks a helper that is done more (DEV-225): at work again from now, for an hour, its turn taking a place as any of a
       * helper's does, where it worked before, its copy as it left it or its change's worktree, the only one writing there
       * until it reports. Its agent carries on its own conversation where its session is still there; where it went, as when
       * Althar restarted, it starts again from its thread so far, and its lead is told so. Its answer comes back as its result
       * did (`deliver`). One stopped, that couldn't go on, or let go as its task settled, can't be asked.
       */
      const ask: Helpers['Service']['ask'] = (input) =>
        provide(
          asking.withLock(
            input.taskId,
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              const message = input.message.trim()
              if (message === '') return 'Say what to ask it, whole: it remembers what it read and did, but nothing of your conversation.'
              if (yield* settled(input.taskId))
                return `This task has settled, and its helpers were let go with it: none can be asked more. Do it yourself, or ${START_ANOTHER}.`
              const [helper] = yield* sql<{
                id: string
                name: string
                threadId: string
                agentId: string
                model: string | null
                state: string
                projectId: ProjectId
                folderId: string | null
                copyPath: string | null
                asks: number
                askedAt: string | null
                endedAt: string | null
                unanswered: string | null
                letGoAt: string | null
              }>`
                SELECT id, name, thread_id, agent_id, model, state, project_id, folder_id, copy_path, asks, asked_at, ended_at,
                  unanswered, let_go_at
                FROM helpers WHERE task_id = ${input.taskId} AND (id = ${input.helper} OR lower(name) = lower(${input.helper.trim()}))
                ORDER BY state = 'done' AND let_go_at IS NULL DESC, started_at DESC, rowid DESC LIMIT 1`
              if (helper === undefined) return `This task has no helper "${input.helper}": start_helper starts one.`
              const name = `"${helper.name}"`
              if (helper.state === 'working')
                return `Helper ${name} is at work already: what it says comes to you as a new turn. Ask it more once it has.`
              if (helper.state !== 'done' || helper.letGoAt !== null)
                return `Helper ${name} ${helper.state === 'stopped' ? 'was stopped' : helper.state === 'failed' ? "couldn't go on" : 'was let go'}, so it can't be asked more: ${START_ANOTHER}.`
              const atWork = yield* working(input.taskId)
              if (atWork.length >= HELPERS_AT_WORK_OR_WAITING) return atTheMost(atWork)
              // Where it worked: its copy, as it left it, or its change's worktree, the only one writing there until it reports.
              const [folder] = yield* sql<{ name: string | null; ready: number }>`
                SELECT name, (device_id = ${instance.deviceId} AND access = 'write' AND state = 'ready') AS ready FROM folders
                WHERE task_id = ${input.taskId} AND (${helper.folderId} IS NULL OR id = ${helper.folderId})
                ORDER BY ready DESC, created_at LIMIT 1`
              const changeWords = folder?.name == null ? 'the task’s change' : `“${folder.name}”`
              if (helper.copyPath === null ? folder?.ready !== 1 : !existsSync(helper.copyPath))
                return `${helper.copyPath === null ? `The worktree of ${changeWords}, where helper ${name} worked,` : `Helper ${name}'s copy of ${changeWords}`} is gone, so it can't be asked more: ${START_ANOTHER}.`
              const [busy] =
                helper.copyPath === null
                  ? yield* sql<{ name: string }>`
                      SELECT name FROM helpers WHERE folder_id = ${helper.folderId} AND state = 'working' AND copy_path IS NULL LIMIT 1`
                  : []
              if (busy !== undefined)
                return `Helper "${busy.name}" works on ${changeWords} now, the only one writing there: ask ${name} once it has reported.`
              const named = (yield* modelNamer)({ key: 'implement', agentId: helper.agentId, model: helper.model, skipped: false })
              const where = helper.copyPath === null ? `on ${changeWords}` : `in its copy of ${changeWords}`
              // At work again, from now: its hour starts again, its clock runs, and what it says from here is its answer.
              const [asked] = yield* delivering.withLock(
                helper.id,
                sql<{ asks: number }>`UPDATE helpers SET state = 'working', asks = asks + 1, asked_at = ${yield* timestamp},
                  ended_at = NULL, unanswered = NULL WHERE id = ${helper.id} AND state = 'done' AND let_go_at IS NULL RETURNING asks`,
              )
              if (asked === undefined) return `Helper ${name} was let go just now, so it can't be asked more: ${START_ANOTHER}.`
              // As it was: done, to be asked again, where its ask goes no further than this.
              const asBefore = sql`UPDATE helpers SET state = 'done', asks = ${helper.asks}, asked_at = ${helper.askedAt},
                ended_at = ${helper.endedAt}, unanswered = ${helper.unanswered} WHERE id = ${helper.id} AND state = 'working'`.pipe(
                Effect.ignore,
              )
              // Its agent carries on where its session is still there; where it went, it starts again, from its thread so far.
              const running = yield* sessions.running(helper.threadId)
              const kept = Option.isSome(running) && !running.value.stopping
              const refused = yield* Effect.gen(function* () {
                if (kept) return undefined
                const started = yield* Effect.exit(sessions.startLast(helper.threadId))
                if (started._tag === 'Success' && started.value) return undefined
                yield* asBefore
                return `Helper ${name} couldn't be asked: its agent didn't start again. Ask it later, or ${START_ANOTHER}.`
              })
              if (refused !== undefined) return refused
              // Said in both threads, then sent: where any of it fails, it is done again, as it was.
              yield* Effect.gen(function* () {
                const lead = yield* leadThreadOf(input.taskId)
                if (lead !== undefined)
                  yield* addItem({ projectId: helper.projectId, threadId: lead }, 'notice', {
                    source: 'runtime',
                    severity: 'info',
                    title: `Helper · ${helper.name}, asked more, ${where} (${named}).`,
                    description: null,
                    // Its row of the work again, opening in place to all it did, this too.
                    step: {
                      kind: 'helper',
                      name: helper.name,
                      branch: `asked more, ${where}, ${named}`,
                      toward: null,
                      thread: helper.threadId,
                    },
                  })
                // On its own thread, what it was asked: read with the rest of its work, and by an agent that starts it again.
                const line = message.split('\n')[0] ?? ''
                const short = line.length > 120 ? `${line.slice(0, 120).trimEnd()}…` : line
                yield* addItem({ projectId: helper.projectId, threadId: helper.threadId }, 'notice', {
                  source: 'runtime',
                  severity: 'info',
                  title: `The lead asked: ${short}`,
                  description: short === message ? null : message,
                })
                yield* sessions.send({
                  envelope: yield* envelope('thread.send', { threadId: helper.threadId }),
                  threadId: helper.threadId,
                  body: [
                    "The lead asks you more, in its own words, not the person's:",
                    message,
                    helper.copyPath === null
                      ? `You work in the worktree of ${changeWords} again, which may have changed since you ended: you're the only one writing there until you end.`
                      : 'You work in your copy again, as you left it.',
                    'When you are done, end your turn with your answer, short: that last message is what the lead reads, as a new turn.',
                  ].join('\n\n'),
                  origin: 'news',
                  quiet: true,
                })
              }).pipe(Effect.onError(() => asBefore))
              yield* touchTask(input.taskId).pipe(Effect.ignore)
              const next = `Its answer comes to you as a new turn when it ends. Don't wait or poll for it${helper.copyPath === null ? ", don't write in that worktree meanwhile" : ''}, and don't say what it will answer: carry on, or end your turn.`
              return kept
                ? `Asked "${helper.name}" on ${named}, which goes on from what it read and did, ${where}. ${next}`
                : `Asked "${helper.name}" on ${named}. Its agent had stopped since it ended, so it starts again ${where}, reading its thread so far: what it said and ran, though not all it read. ${next}`
            }),
          ),
        )

      const AskAsked = Schema.Struct({ helper: Schema.String, message: Schema.String })
      yield* toolServer.serve([
        defineTool({
          name: 'ask_helper',
          roles: 'lead',
          description:
            'Asks one of your helpers that has ended more, by its name: why it did something, or more of the same ("now the other table"). It goes on from what it read and did, where it worked (its change’s worktree, or its copy as it left it), so say only what is new. Its answer comes to you as a new turn, as its result did; don’t wait or poll for it. A helper that ended is kept until this task settles or stop_helper lets it go, even one that couldn’t answer what you asked; one stopped, or that couldn’t go on, can’t be asked: start another. Each ask is at work as a helper is, among the four at once and the ten at work or waiting, for an hour.',
          input: {
            type: 'object',
            properties: {
              helper: { type: 'string', description: 'Its name, as you started it.' },
              message: { type: 'string', description: 'What to ask or tell it, whole.' },
            },
            required: ['helper', 'message'],
          },
          decode: AskAsked,
          call: (asked, access) =>
            access.taskId === null
              ? Effect.fail(new ToolRefused({ message: 'Helpers are a task lead’s.' }))
              : ask({ taskId: access.taskId, helper: asked.helper, message: asked.message }),
        }),
      ])

      return Helpers.of({ start, stop, ask, working: (taskId) => provide(working(taskId)), lookAtHours: provide(overTime) })
    }),
  )
}
