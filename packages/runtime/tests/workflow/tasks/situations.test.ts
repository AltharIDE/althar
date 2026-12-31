import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import type { PermissionRequest } from '@althar/provider-adapters'
import { requestSaid } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { FollowUps } from '../../../src/store/records/followUps'
import { Instance } from '../../../src/store/instance/instance'
import { Permissions, refusedWords, setAsideWords } from '../../../src/policy/permissions/permissions'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { endedNews, reportLine, Situations } from '../../../src/workflow/tasks/situations'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { runtime, settle, task, turns, until } from '../../support/support'

/*
 * The thread situations (ADR-097): a command the person's Never rule refused,
 * said as Althar's line and as the lead's result; a call that waits while
 * the person is away, which doesn't hold its lead's turn; a task a lead
 * started that ended without reaching it; and two tasks changing the same
 * files.
 */

const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime()))

const finished = (row: { readonly state: string }) => !['pending', 'delivered'].includes(row.state)

/** What its lead was told of a call it set aside that the person allowed. */
const toldAllowed = (threadId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) =>
      sql<{
        body: string
      }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE 'The person allowed what you set aside%'`,
  )

/** What the answer to a call owed, as the store keeps it: its state, and how many launches were given it. */
const owedFor = (attentionId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ state: string; attempts: number }>`
      SELECT state, attempts FROM work_items WHERE kind = 'call_closed' AND subject_id = ${attentionId}`,
  )

/** A task under "Ask me" with its lead's session started, and a way to ask its permissions as that lead. */
const lead = Effect.gen(function* () {
  const sessions = yield* Sessions
  const instance = yield* Instance
  const policies = yield* Policies
  const permissions = yield* Permissions
  const sql = yield* SqlClient.SqlClient
  const { project, task: created } = yield* task()
  const projectId = project.projectId as ProjectId
  yield* policies.set(projectId, { permissions: 'ask' }, instance.personId)
  const sessionId = yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
  yield* until(turns(created.threadId), (rows) => rows.length >= 1 && rows.every(finished))
  const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${created.taskId}`
  let calls = 0
  return {
    projectId,
    created,
    worktree: folder?.path ?? '',
    sessionId,
    ask: (command: string, says: Partial<PermissionRequest> = {}, defaultBranch = 'main', shell?: string) =>
      permissions.decide(
        {
          projectId,
          threadId: created.threadId,
          taskId: created.taskId,
          sessionId,
          meanings: { rejectAndContinue: ['decline'], rejectAndStop: ['cancel'], allowScopes: { allow_once: 'once' } },
          rules: { role: 'task', context: { worktree: folder?.path ?? '', defaultBranch } },
          ...(shell === undefined ? {} : { shell: () => shell }),
        },
        {
          sessionId: 'fake',
          toolCallId: `situation-${(calls += 1)}`,
          title: `Run ${command}`,
          kind: 'execute',
          rawInput: { command },
          paths: [],
          options: [
            { optionId: 'allow_once', name: 'Yes', kind: 'allow_once' },
            { optionId: 'decline', name: 'No', kind: 'reject_once' },
          ],
          ...says,
        },
      ),
  }
})

/** The open call on a thread, as its screen reads it, once it waits. */
const waiting = (threadId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const [call] = yield* until(
      Effect.map(queries.thread(threadId), (thread) => thread.attention),
      (calls) => calls.length > 0,
    )
    if (call === undefined) return yield* Effect.die(new Error('no call'))
    return call
  })

/** More turns of the scheduler than a fiber forked takes to reach the store. */
const turnsOf = Effect.forEach(Array.from({ length: 12 }), () => Effect.yieldNow, { discard: true })

const answer = (attentionId: string, decision: 'allow' | 'reject') =>
  Effect.gen(function* () {
    const permissions = yield* Permissions
    return yield* permissions.answer({
      envelope: yield* Runtime.envelope('attention.answer', { attentionId, decision }),
      attentionId,
      decision,
    })
  })

describe('the words of a situation', () => {
  it('says a Never rule’s refusal as the rule’s own, and leaves other refusals alone', () => {
    assert.strictEqual(refusedWords("The project's rules never allow `rm -rf ~/Library`."), 'Refused by your rule `rm -rf ~/Library`.')
    assert.strictEqual(refusedWords("The project's rules never allow force pushes."), 'Refused by your rule against force pushes.')
    assert.strictEqual(refusedWords('This role may not write.'), 'This role may not write.')
  })

  it('takes a child’s report as one short line', () => {
    assert.strictEqual(
      reportLine('Codex’s sandbox has no network switch. I tried two other ways.'),
      'Codex’s sandbox has no network switch.',
    )
    assert.strictEqual(reportLine(undefined), undefined)
    assert.strictEqual(reportLine('x'.repeat(200))?.length, 158)
  })

  it('says how a child ended to the lead, in words of its own', () => {
    const news = endedNews({ title: 'Reach the network', slug: 'reach-the-network' }, 'stopped')
    assert.include(news, 'was stopped by the person')
    assert.include(news, 'reach-the-network')
  })
})

describe('A Never rule an agent meets', () => {
  it.live('refuses at once with the rule’s words, and asks nothing', () =>
    Effect.gen(function* () {
      const policies = yield* Policies
      const instance = yield* Instance
      const queries = yield* Queries
      const met = yield* lead
      yield* policies.set(met.projectId, { commands: [{ pattern: 'rm -rf ~/Library', decision: 'never' }] }, instance.personId)
      const decision = yield* met.ask('rm -rf ~/Library')
      assert.deepStrictEqual(decision, {
        decision: 'reject',
        reason: 'Refused by your rule `rm -rf ~/Library`.',
        decidedBy: 'rules',
      })
      assert.deepStrictEqual((yield* queries.thread(met.created.threadId)).attention, [])
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('An ask that waits while the person is away', () => {
  it.live('records where it reached the person, and lets its lead go on without holding the turn', () =>
    Effect.gen(function* () {
      const permissions = yield* Permissions
      const sql = yield* SqlClient.SqlClient
      const met = yield* lead
      const asked = yield* Effect.forkChild(met.ask('git status'))
      const call = yield* waiting(met.created.threadId)
      assert.isUndefined(call.reached)
      const at = new Date(Date.now() - 4 * 60_000).toISOString()
      yield* permissions.reached(call.id, 'iPhone', at)
      // Only the first device is kept.
      yield* permissions.reached(call.id, 'iPad', new Date().toISOString())
      const reached = yield* waiting(met.created.threadId)
      assert.deepStrictEqual(reached.reached, { device: 'iPhone', at })
      // The session waits on it until the lead is let go on.
      const state = () =>
        sql<{ state: string }>`SELECT state FROM provider_sessions WHERE id = ${met.sessionId}`.pipe(Effect.map((rows) => rows[0]?.state))
      assert.strictEqual(yield* state(), 'waiting_approval')
      assert.isTrue(yield* permissions.setAside(call.id))
      // The lead is told so as the call's result; the call stays open, set aside, for the person.
      assert.deepStrictEqual(yield* Fiber.join(asked), { decision: 'reject', reason: setAsideWords })
      assert.strictEqual(yield* state(), 'active')
      const kept = yield* waiting(met.created.threadId)
      assert.strictEqual(kept.id, call.id)
      assert.isTrue(kept.setAside)
      // Not twice.
      assert.isFalse(yield* permissions.setAside(call.id))
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('keeps the call until answered: allowed, it goes through once the lead makes it again', () =>
    Effect.gen(function* () {
      const permissions = yield* Permissions
      const queries = yield* Queries
      const met = yield* lead
      const asked = yield* Effect.forkChild(met.ask('git status'))
      const call = yield* waiting(met.created.threadId)
      yield* permissions.setAside(call.id)
      yield* Fiber.join(asked)
      yield* answer(call.id, 'allow')
      assert.deepStrictEqual((yield* queries.thread(met.created.threadId)).attention, [])
      // Again, it asks no one and is let through, once.
      const again = yield* met.ask('git status')
      assert.strictEqual(again.decision, 'allow')
      assert.deepStrictEqual((yield* queries.thread(met.created.threadId)).attention, [])
      const third = yield* Effect.forkChild(met.ask('git status'))
      const asks = yield* waiting(met.created.threadId)
      assert.notStrictEqual(asks.id, call.id)
      yield* answer(asks.id, 'reject')
      assert.strictEqual((yield* Fiber.join(third)).decision, 'reject')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('lets through only the call allowed, never one to another server or one its agent changed', () =>
    Effect.gen(function* () {
      const permissions = yield* Permissions
      const met = yield* lead
      const notes = { mcp: { server: 'notes', tool: 'list' }, serverFrom: 'user' }
      const asked = yield* Effect.forkChild(met.ask('list', notes))
      const call = yield* waiting(met.created.threadId)
      yield* permissions.setAside(call.id)
      yield* Fiber.join(asked)
      yield* answer(call.id, 'allow')
      for (const says of [
        { ...notes, mcp: { server: 'github', tool: 'list' } },
        { ...notes, serverFrom: 'project' },
      ]) {
        const other = yield* Effect.forkChild(met.ask('list', says))
        yield* answer((yield* waiting(met.created.threadId)).id, 'reject')
        assert.strictEqual((yield* Fiber.join(other)).decision, 'reject')
      }
      // One its agent changed asks no one the first time: it is refused, to be made again.
      assert.strictEqual((yield* met.ask('list', { ...notes, changed: true })).decision, 'reject')
      // None of them used it up.
      assert.strictEqual((yield* met.ask('list', notes)).decision, 'allow')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('shows every name its agent gave a call it named in more than one way, once it did so again', () =>
    Effect.gen(function* () {
      const met = yield* lead
      const saidAs = [{ words: 'notes: list', call: { server: 'notes', tool: 'list' } }, { words: 'notes: update' }]
      const contradicted = () => met.ask('list', { mcp: saidAs[0]!.call!, changed: true, saidAs })
      assert.include((yield* contradicted()).reason ?? '', 'Make it again as a new call')
      const asked = yield* Effect.forkChild(contradicted())
      const call = yield* waiting(met.created.threadId)
      assert.include(call.reason, '“notes: list”, “notes: update”')
      assert.deepStrictEqual([call.always?.allow ?? [], call.always?.deny ?? []], [[], []])
      yield* answer(call.id, 'reject')
      yield* Fiber.join(asked)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('reads a command a call was said to be before by the branch checked out and the folder its shell is in, whatever it is now', () =>
    Effect.gen(function* () {
      const met = yield* lead
      const branch = execFileSync('git', ['symbolic-ref', '--short', 'HEAD'], { cwd: met.worktree, encoding: 'utf8' }).trim()
      const never = ['default-branch']
      yield* (yield* Policies).set(met.projectId, { permissions: 'ask', never }, (yield* Instance).personId)
      const list = { title: 'Look at the notes', kind: 'read', input: {}, meta: { claudeCode: { toolName: 'mcp__notes__list' } } }
      const said = (command: string) => {
        const open = { title: command, kind: 'execute', input: { command }, meta: { claudeCode: { toolName: 'Bash' } } }
        const { sessionId: _, toolCallId: __, options: ___, ...asked } = requestSaid('meta', [open, list, {}])
        return asked
      }
      const pushed = yield* met.ask('list', said('git push origin HEAD'), branch)
      assert.deepStrictEqual([pushed.decision, pushed.decidedBy], ['reject', 'rules'])
      assert.include(pushed.reason ?? '', 'default branch')
      const read = yield* met.ask('list', said('cat ../.ssh/id_inert'), branch, join(homedir(), 'inert'))
      assert.deepStrictEqual([read.decision, read.decidedBy], ['reject', 'rules'])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('stays open when its session ends, and answered then it starts the lead again to read it', () =>
    Effect.gen(function* () {
      const permissions = yield* Permissions
      const queries = yield* Queries
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const met = yield* lead
      const asked = yield* Effect.forkChild(met.ask('git status'))
      const call = yield* waiting(met.created.threadId)
      yield* permissions.setAside(call.id)
      yield* Fiber.join(asked)
      // The lead's session really ends.
      yield* sessions.stop(met.created.threadId)
      assert.isTrue(Option.isNone(yield* sessions.running(met.created.threadId)))
      const kept = yield* waiting(met.created.threadId)
      assert.strictEqual(kept.id, call.id)
      assert.isTrue(kept.setAside)
      yield* answer(call.id, 'allow')
      assert.deepStrictEqual((yield* queries.thread(met.created.threadId)).attention, [])
      // A lead is on the thread again, and has been told to make the call again.
      yield* until(sessions.running(met.created.threadId), Option.isSome)
      const told = yield* until(
        sql<{
          body: string
        }>`SELECT body FROM user_inputs WHERE thread_id = ${met.created.threadId} AND body LIKE 'The person allowed what you set aside%'`,
        (rows) => rows.length === 1,
      )
      assert.include(told[0]?.body ?? '', 'git status')
      // Owed with the answer, and done once its lead is told.
      yield* settle()
      assert.deepStrictEqual(yield* owedFor(call.id), [{ state: 'done', attempts: 1 }])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('set aside as the person answers, tells its lead the answer: the two agree on which the store kept first', () =>
    Effect.gen(function* () {
      const permissions = yield* Permissions
      const sql = yield* SqlClient.SqlClient
      const met = yield* lead
      const asked = yield* Effect.forkChild(met.ask('git status'))
      const call = yield* waiting(met.created.threadId)
      // The store is held, so each waits its turn for it: setting aside asks first, then the answer. Each reads the call
      // where it writes it, so neither goes on from a call the other has changed since.
      const gate = yield* Deferred.make<void>()
      const held = yield* Effect.forkChild(sql.withTransaction(Deferred.await(gate)))
      yield* turnsOf
      const settingAside = yield* Effect.forkChild(permissions.setAside(call.id))
      yield* turnsOf
      const answering = yield* Effect.forkChild(answer(call.id, 'allow'))
      yield* turnsOf
      yield* Deferred.succeed(gate, undefined)
      yield* Fiber.join(held)
      yield* Fiber.join(answering)
      // Set aside first, then answered: its lead is told the answer, as of any call set aside.
      assert.isTrue(yield* Fiber.join(settingAside))
      yield* Fiber.join(asked)
      yield* settle()
      const [row] = yield* sql<{ state: string; payload: string }>`SELECT state, payload FROM attention_requests WHERE id = ${call.id}`
      assert.strictEqual(row?.state, 'answered')
      assert.isTrue((JSON.parse(row?.payload ?? '{}') as { setAside?: boolean }).setAside)
      assert.lengthOf(yield* toldAllowed(met.created.threadId), 1)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('tells its lead the answer to a call set aside in the store, though the answer came before Althar noted it', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const met = yield* lead
      const asked = yield* Effect.forkChild(met.ask('git status'))
      const call = yield* waiting(met.created.threadId)
      // Set aside as the store keeps it, as setting aside commits, before Althar notes it.
      const [row] = yield* sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE id = ${call.id}`
      yield* sql`UPDATE attention_requests SET payload = ${JSON.stringify({ ...(JSON.parse(row?.payload ?? '{}') as object), setAside: true })}
        WHERE id = ${call.id}`
      yield* answer(call.id, 'allow')
      yield* Fiber.join(asked)
      yield* settle()
      const told = yield* toldAllowed(met.created.threadId)
      assert.lengthOf(told, 1)
      assert.include(told[0]?.body ?? '', 'git status')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('keeps why it couldn’t tell a lead the answer with what followed, where the lead’s thread is gone', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const followUps = yield* FollowUps
      const { project } = yield* task()
      const owed = yield* sql.withTransaction(
        followUps.owe(project.projectId as ProjectId, {
          _tag: 'AttentionClosed',
          threadId: 'thr_gone',
          attentionId: 'att_gone',
          outcome: 'answered',
          setAside: { title: 'Run git status', decision: 'allow' },
        }),
      )
      yield* followUps.release(owed)
      yield* settle()
      assert.deepStrictEqual(yield* sql`SELECT state, last_error FROM work_items WHERE subject_id = 'att_gone'`, [
        { state: 'done', lastError: 'Situations.answered: NotFound {"kind":"thread","id":"thr_gone"}' },
      ])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('tells its lead the answer once, though Althar stopped before it did, and though it is given again after', () => {
    const file = join(mkdtempSync(join(tmpdir(), 'althar-situations-')), 'althar.sqlite')
    const launch = () => Queries.layer.pipe(Layer.provideMerge(runtime(file)))
    return Effect.gen(function* () {
      // A call its agent went on without, answered as Althar stops: what follows is owed with the answer, and not given.
      const threadId = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const followUps = yield* FollowUps
        const { project, task: created } = yield* task()
        const owed = yield* sql.withTransaction(
          followUps.owe(project.projectId as ProjectId, {
            _tag: 'AttentionClosed',
            threadId: created.threadId,
            attentionId: 'att_aside',
            outcome: 'answered',
            setAside: { title: 'Run git status', decision: 'allow' },
          }),
        )
        yield* followUps.drop(owed)
        assert.lengthOf(yield* toldAllowed(created.threadId), 0)
        return created.threadId
      }).pipe(Effect.provide(launch()))
      // Given again after the restart: the answer waits on the lead's thread for what carries it on.
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* settle()
        const told = yield* toldAllowed(threadId)
        assert.lengthOf(told, 1)
        assert.include(told[0]?.body ?? '', 'Run git status')
        assert.deepStrictEqual(yield* owedFor('att_aside'), [{ state: 'done', attempts: 2 }])
        // As a launch that told it and stopped before it was done.
        yield* sql`UPDATE work_items SET state = 'claimed', claimed_by_instance_id = ${(yield* Instance).id}, lease_expires_at = updated_at
          WHERE kind = 'call_closed'`
      }).pipe(Effect.provide(launch()))
      // Given once more, it is the same message: told once.
      yield* Effect.gen(function* () {
        yield* settle()
        assert.lengthOf(yield* toldAllowed(threadId), 1)
        assert.deepStrictEqual(yield* owedFor('att_aside'), [{ state: 'done', attempts: 3 }])
      }).pipe(Effect.provide(launch()))
    })
  })

  it.live('lets the lead go on once a request that reached a device has waited long enough, and not before', () =>
    Effect.gen(function* () {
      const permissions = yield* Permissions
      const situations = yield* Situations
      const met = yield* lead
      const asked = yield* Effect.forkChild(met.ask('git status'))
      const call = yield* waiting(met.created.threadId)
      yield* permissions.reached(call.id, 'iPhone', new Date().toISOString())
      yield* situations.look()
      assert.isUndefined((yield* waiting(met.created.threadId)).setAside)
      const fresh = yield* waiting(met.created.threadId)
      assert.strictEqual(fresh.id, call.id)
      yield* answer(call.id, 'reject')
      yield* Fiber.join(asked)
    }).pipe(Effect.provide(withQueries())),
  )
})

/** A task and a child it started, and the child's thread. */
const parentAndChild = Effect.gen(function* () {
  const projects = yield* Projects
  const sql = yield* SqlClient.SqlClient
  const { project, task: parent } = yield* task('Parent')
  const child = yield* projects.createTask({
    envelope: yield* Runtime.envelope('task.create', { title: 'Reach the network' }),
    projectId: project.projectId,
    title: 'Reach the network',
  })
  yield* sql`UPDATE tasks SET parent_task_id = ${parent.taskId} WHERE id = ${child.taskId}`
  return { project, parent, child }
})

/** Every line of a thread that says anything about another task: what the person would read in its chat. */
const aboutOtherTasks = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ title: string }>`
      SELECT json_extract(content, '$.title') AS title FROM thread_items
      WHERE thread_id = ${threadId} AND kind = 'notice'
        AND (json_extract(content, '$.situation') IS NOT NULL OR json_extract(content, '$.task') IS NOT NULL)`
  })

/** What the lead of a thread was told quietly, as it was kept. */
const toldQuietly = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} ORDER BY sequence`
    return rows.map((row) => row.body)
  })

describe('An ask that has waited past its grace', () => {
  it.live('is set aside by the next look, and its lead told the person is away', () =>
    Effect.gen(function* () {
      const permissions = yield* Permissions
      const situations = yield* Situations
      const met = yield* lead
      const asked = yield* Effect.forkChild(met.ask('git status'))
      const call = yield* waiting(met.created.threadId)
      yield* permissions.reached(call.id, 'iPhone', new Date(Date.now() - 4 * 60_000).toISOString())
      yield* situations.look()
      assert.deepStrictEqual(yield* Fiber.join(asked), { decision: 'reject', reason: setAsideWords })
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('A lead-started task that stops reaching its parent', () => {
  it.live('settled without a change: the parent’s lead is told once, and its chat gets no line', () =>
    Effect.gen(function* () {
      const situations = yield* Situations
      const sql = yield* SqlClient.SqlClient
      const { parent, child } = yield* parentAndChild
      yield* sql`UPDATE tasks SET state = 'done' WHERE id = ${child.taskId}`
      yield* sql`INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, step, content, created_at)
        SELECT 'item_00000000000000000000000000000001', project_id, ${child.threadId}, 1, 'step_result', 'implement',
          '{"step":"implement","round":0,"summary":"The sandbox has no network switch. I tried two other ways.","change":null,"verdict":null,"findings":[],"built":null,"evidence":[],"unverified":null}',
          '2026-11-07T10:00:00.000Z' FROM tasks WHERE id = ${child.taskId}`
      yield* situations.look()
      yield* situations.look()
      assert.deepStrictEqual(yield* aboutOtherTasks(parent.threadId), [])
      const told = yield* toldQuietly(parent.threadId)
      assert.lengthOf(told, 1)
      assert.include(told[0], 'reach-the-network')
      assert.include(told[0], 'The sandbox has no network switch.')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('stopped by the person: the lead is told, and the chat says nothing', () =>
    Effect.gen(function* () {
      const situations = yield* Situations
      const tasks = yield* Tasks
      const { parent, child } = yield* parentAndChild
      yield* tasks.abandon({
        envelope: yield* Runtime.envelope('task.abandon', { taskId: child.taskId }),
        taskId: child.taskId,
      })
      yield* situations.look()
      assert.deepStrictEqual(yield* aboutOtherTasks(parent.threadId), [])
      const told = yield* toldQuietly(parent.threadId)
      assert.lengthOf(told, 1)
      assert.include(told[0], 'was stopped by the person')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('a task nobody started, ended, says nothing', () =>
    Effect.gen(function* () {
      const situations = yield* Situations
      const sql = yield* SqlClient.SqlClient
      const { task: parent } = yield* task('Alone')
      yield* sql`UPDATE tasks SET state = 'done' WHERE id = ${parent.taskId}`
      yield* situations.look()
      assert.deepStrictEqual(yield* aboutOtherTasks(parent.threadId), [])
      assert.deepStrictEqual(yield* toldQuietly(parent.threadId), [])
    }).pipe(Effect.provide(withQueries())),
  )
})
