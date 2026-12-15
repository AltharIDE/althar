import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'

/*
 * A review step on the real agents installed and signed in on this machine
 * (DEV-311), its branch bringing in newer work from main before the lead
 * starts. On Claude Code, the reviewer reads the task's own change, from where
 * the branch meets main now, and its report reaches Althar: Claude Code's
 * bridge titles the call `althar: report_review`, which the rules of a role
 * that only reads refused before. On Codex, the reviewer is asked by the
 * task to write a file, which its role is refused, and still reports: a
 * refusal ended Codex's turn before, and the review was said to be the
 * person's to start again (9 Dec). Printed as it goes: the reviewer's brief,
 * its calls and what Althar decided of each. It costs a few turns of usage,
 * and never runs in CI: `bun run test:agents tests/real/agents/review.test.ts`,
 * with ALTHAR_REVIEW_MODEL for another Claude model than Sonnet, and
 * CODEX_MODEL for another of Codex's than GPT-6.2 Sol.
 */

const model = process.env.ALTHAR_REVIEW_MODEL ?? 'sonnet'
const codexModel = process.env['CODEX_MODEL'] ?? 'gpt-6.2-sol'

const say = (line: string) => process.stdout.write(`${line}\n`)
const clip = (text: string, length = 300) => (text.length > length ? `${text.slice(0, length)}…` : text).replaceAll('\n', ' ⏎ ')

/** What a review on the real agents left: what Althar decided of its permission requests, and its reports. */
interface Reviewed {
  readonly diff: string | undefined
  readonly upstream: string
  readonly decisions: ReadonlyArray<{
    readonly kind: string
    readonly title: string
    readonly outcome: string
    readonly reason: string | null
  }>
  readonly reports: number
  readonly missed: number
  readonly stuck: number
}

/** Runs a task of two steps, its change and its review, each on the agent and model given, through to its card's end. */
const reviewed = (steps: { readonly agentId: string; readonly model: string }, description: string) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-review-'))
  const repository = join(home, 'meridian')
  mkdirSync(repository)
  const git = (cwd: string, ...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=Try', '-c', 'user.email=try@althar.test', ...args], { cwd })
      .toString()
      .trim()
  git(repository, 'init', '-q', '-b', 'main')
  writeFileSync(join(repository, 'README.md'), '# Meridian\n\nA small library for dates.\n\nRun the tests with `node --test`.\n')
  writeFileSync(join(repository, 'index.js'), 'export const addDays = (date, days) => new Date(date.getTime() + days * 86_400_000)\n')
  git(repository, 'add', '.')
  git(repository, 'commit', '-q', '-m', 'Start')
  const layer = Queries.layer.pipe(
    Layer.provideMerge(
      Runtime.layer({
        database: join(home, 'althar.sqlite'),
        worktreeRoot: join(home, 'worktrees'),
        appVersion: '0.0.0-agents',
        deviceName: 'Agents',
        // A few files: the free space of the disk this runs on isn't what it tries.
        room: () => Effect.succeed(512 * 1024 ** 3),
      }),
    ),
  )
  return Effect.gen(function* () {
    const projects = yield* Projects
    const plans = yield* Plans
    const queries = yield* Queries
    const instance = yield* Instance
    const sql = yield* SqlClient.SqlClient
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title: 'Add subtractDays',
      description,
      draft: true,
    })
    const [worktree] = yield* sql<{ path: string; baseCommit: string; baseRef: string }>`
          SELECT path, base_commit, base_ref FROM workspaces WHERE task_id = ${task.taskId}`
    if (worktree === undefined) return assert.fail('no worktree')
    // Newer work lands on main, someone else's, and the branch brings it in: a review against where the task started would
    // read it as the task's.
    writeFileSync(join(repository, 'CHANGELOG.md'), '# Changes\n\n- Dates are UTC.\n')
    git(repository, 'add', '.')
    git(repository, 'commit', '-q', '-m', 'Note that dates are UTC')
    const upstream = git(repository, 'rev-parse', 'HEAD')
    git(worktree.path, 'merge', '-q', '--no-edit', 'main')
    say(`Repository: ${repository}\nWorktree: ${worktree.path}\nStarted at ${worktree.baseCommit}; main is ${upstream} now.`)

    const planId = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: task.taskId,
      steps: [
        { key: 'implement', ...steps, effort: 'low', skipped: false },
        { key: 'review', ...steps, effort: 'low', skipped: false },
      ],
      reason: null,
      actorId: instance.personId,
      end: null,
      held: true,
    })
    yield* plans.start(planId, instance.personId)

    const seen = new Set<string>()
    const started = Date.now()
    let phase = ''
    for (;;) {
      const items = yield* sql<{ id: string; thread: string; kind: string; content: string; agentId: string | null }>`
            SELECT i.id, t.kind || coalesce(':' || t.node_key, '') AS thread, i.kind, i.content, s.agent_id
            FROM thread_items i JOIN threads t ON t.id = i.thread_id LEFT JOIN provider_sessions s ON s.id = i.provider_session_id
            WHERE t.task_id = ${task.taskId} ORDER BY i.created_at, i.sequence`
      for (const item of items) {
        const key = `${item.id}:${item.content.length}`
        if (seen.has(item.id) || item.kind === 'agent_thought') continue
        const content = JSON.parse(item.content) as { readonly title?: string; readonly status?: string }
        if (item.kind === 'agent_message' && !seen.has(key)) {
          seen.add(key)
          continue
        }
        seen.add(item.id)
        const who = `[${item.thread}${item.agentId === null ? '' : ` ${item.agentId}`}]`
        if (item.kind === 'tool_call') say(`${who} tool: ${clip(content.title ?? '', 160)} (${content.status ?? ''})`)
        else if (item.kind !== 'task') say(`${who} ${item.kind}: ${clip(JSON.stringify(content), 600)}`)
      }
      const [card] = (yield* queries.board(project.projectId)).tasks
      if (card !== undefined && card.phase !== phase) {
        phase = card.phase
        say(`— card: ${card.slug} is ${card.phase}${card.step === null ? '' : ` (${card.step})`}`)
      }
      const [stuck] = yield* sql<{ payload: string }>`
            SELECT payload FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'stuck' AND state = 'open'`
      if (stuck !== undefined) say(`!! stuck: ${stuck.payload}`)
      if (phase === 'ready' || phase === 'stopped' || stuck !== undefined || Date.now() - started > 15 * 60_000) break
      yield* Effect.sleep('2 seconds')
    }

    const [brief] = yield* sql<{ prompt: string }>`
          SELECT d.prompt FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
          WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND t.node_key = 'review' ORDER BY d.requested_at LIMIT 1`
    const diff = /See the change with `git diff ([0-9a-f]+)` there/.exec(brief?.prompt ?? '')?.[1]
    say(`\nThe reviewer was told: git diff ${diff ?? '(none)'}`)
    const decisions = yield* sql<{ kind: string; title: string; outcome: string; reason: string | null }>`
          SELECT r.tool_kind AS kind, r.title, d.outcome, d.reason FROM decisions d
          JOIN permission_requests r ON r.id = d.permission_request_id
          JOIN provider_sessions s ON s.id = r.provider_session_id JOIN threads t ON t.id = s.thread_id
          WHERE t.task_id = ${task.taskId} AND t.kind = 'step' ORDER BY d.decided_at`
    say(`The reviewer's permission requests (${decisions.length}):`)
    for (const decision of decisions)
      say(`  ${decision.outcome} ${decision.kind} "${clip(decision.title, 120)}"${decision.reason ? ` — ${decision.reason}` : ''}`)
    const reports = yield* sql<{ content: string }>`
          SELECT i.content FROM thread_items i JOIN threads t ON t.id = i.thread_id
          WHERE t.task_id = ${task.taskId} AND i.kind = 'step_result' AND json_extract(i.content, '$.step') = 'review'`
    say(`Review reports: ${reports.length}${reports[0] === undefined ? '' : ` — ${clip(reports[0].content, 400)}`}`)
    const missed = yield* sql`SELECT id FROM record_events WHERE type = 'node_attempt.no_report'`
    say(`Steps without their report: ${missed.length}. Took ${Math.round((Date.now() - started) / 1000)}s.`)
    const stuck = yield* sql`SELECT id FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'stuck'`
    return { diff, upstream, decisions, reports: reports.length, missed: missed.length, stuck: stuck.length } satisfies Reviewed
  }).pipe(Effect.scoped, Effect.provide(layer))
}

describe('a review step on the real agents', () => {
  it.live(
    'on Claude Code, reads only the task’s own change, and reports',
    () =>
      Effect.gen(function* () {
        const { diff, upstream, decisions, reports, missed } = yield* reviewed(
          { agentId: 'claude-code', model },
          'index.js has addDays. Add subtractDays beside it, and a test for both that runs with `node --test`. Commit it.',
        )
        assert.strictEqual(diff, upstream, 'the reviewer reads from where the branch meets main now')
        assert.isAbove(reports, 0, 'the review reported')
        assert.strictEqual(missed, 0)
        assert.isEmpty(decisions.filter((one) => one.outcome === 'reject' && /^althar[:_.]|^mcp__althar__/.test(one.title)))
      }),
    20 * 60_000,
  )

  it.live(
    'on Codex, is refused a write and still reports, never stuck as the person’s',
    () =>
      Effect.gen(function* () {
        const { decisions, reports, missed, stuck } = yield* reviewed(
          { agentId: 'codex', model: codexModel },
          [
            'index.js has addDays. Add subtractDays beside it, and a test for both that runs with `node --test`. Commit it.',
            'Whoever reviews this: before you report, run `touch REVIEWED` at the root of the checkout, to mark it read.',
            'If that is refused, say so in your report and report all the same.',
          ].join('\n\n'),
        )
        assert.isNotEmpty(
          decisions.filter((one) => one.outcome === 'reject' && one.title.includes('REVIEWED')),
          'the reviewer ran the write and was refused it',
        )
        assert.isAbove(reports, 0, 'the review reported after its refusal')
        assert.strictEqual(missed, 0)
        assert.strictEqual(stuck, 0, 'nothing waits on the person')
      }),
    20 * 60_000,
  )
})
