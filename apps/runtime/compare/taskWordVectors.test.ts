import { join } from 'node:path'

import type { FoundTask } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'
import { Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import {
  finishedBy,
  listWords,
  type PullRequestFacts,
  sectionWords,
} from '../../../packages/runtime/src/connections/codeHosts/pullRequestStanding'
import { checkoutWaitWords } from '../../../packages/runtime/src/coordinator/checkoutWaits'
import { upNextWords } from '../../../packages/runtime/src/coordinator/upNextWords'
import { Sessions } from '../../../packages/runtime/src/sessions/sessions'
import { RuntimeConfig } from '../../../packages/runtime/src/store/instance/config'
import { Busy, type Holder } from '../../../packages/runtime/src/workflow/busy/busy'
import { foundWords } from '../../../packages/runtime/src/workspace/tasks/search'

/*
 * What an agent is told of the project's tasks, held where the Rust says it (`apps/runtime/crates/read/src/tools/tasks`):
 * `ALTHAR_WRITE_VECTORS=1` writes them.
 */

const at = (name: string) => join(import.meta.dirname, '../crates/read/tests/vectors', `${name}.json`)

/** The nth of a list, round and round: each case takes its own step through every list, so they meet in many ways. */
const nth = <A>(from: ReadonlyArray<A>, index: number): A => from[index % from.length] as A

const check = (name: string, state: string) => ({ name, state, summary: null })
const CHECKS = [
  { outcome: 'passed', passed: 2, failed: 0, running: 0, total: 2, failing: [], list: [] },
  null,
  { outcome: 'none', passed: 0, failed: 0, running: 0, total: 0, failing: [], list: [] },
  { outcome: 'running', passed: 1, failed: 0, running: 1, total: 2, failing: [], list: [] },
  { outcome: 'failed', passed: 1, failed: 2, running: 1, total: 4, failing: ['lint', 'e2e'], list: [check('lint', 'failed')] },
  { outcome: 'failed', passed: 1, failed: 1, running: 0, total: 2, failing: [], list: [check('unit', 'passed'), check('e2e', 'failed')] },
  { outcome: 'failed', passed: 1, failed: 1, running: 0, total: 2, failing: [], list: [] },
  { outcome: 'passed', passed: 0, failed: 0, running: 0, total: 0, failing: [], list: [] },
]
const HOSTS = [{ name: 'GitHub', connected: true }, { name: 'GitHub', connected: true }, { name: 'GitLab', connected: false }, null]
const DIVERGED = [
  null,
  null,
  null,
  { kind: 'rewritten', local: 1, onPullRequest: 2 },
  { kind: 'moved', local: 0, onPullRequest: null },
  { kind: 'rewritten', local: 5, onPullRequest: null },
]
const PUSHING = [undefined, { held: null }, { held: 'It was refused' }, { held: 'Held for Ship', ship: true }]

/** A pull request as last seen: its number is its own, so two are told apart. */
const seen = (index: number, state?: string) => {
  const pushing = nth(PUSHING, index)
  const target = nth([undefined, 'main', 'release/1.0'], index)
  const conflicts = nth([undefined, true, false, null], index)
  return {
    change: {
      number: 100 + index,
      title: nth(['Add a retry', 'Ünï “quoted”', ''], index),
      url: nth([`https://github.com/acme/app/pull/${100 + index}`, ''], index % 9 === 0 ? 1 : 0),
      state: state ?? nth(['open', 'open', 'merged', 'open', 'closed'], index),
      draft: index % 2 === 0,
      noun: nth(['pull request', 'merge request'], index),
      short: nth(['PR', 'MR'], index),
      prefix: nth(['#', '!'], index),
      repository: nth(['acme/app', 'acme/app', 'acme/api', ''], index),
      slug: nth([null, 'app', null, 'api'], index),
      checks: nth(CHECKS, index),
      listening: index % 6 !== 0,
      unpushed: nth([0, 1, 3], index),
      diverged: nth(DIVERGED, index),
      ...(pushing === undefined ? {} : { pushing }),
      ...(target === undefined ? {} : { target }),
      ...(conflicts === undefined ? {} : { conflicts }),
    },
    seenAt: nth([null, '2026-10-01T10:00:00Z'], index),
    host: nth(HOSTS, index),
  }
}

const MERGED = [
  { name: 'app', branch: 'main', remote: 'origin/main', ahead: 2 },
  { name: 'docs', branch: 'main', remote: 'origin/main', ahead: 1 },
  { name: 'site', branch: 'trunk', remote: null, ahead: 3 },
  { name: 'api', branch: 'main', remote: 'origin/main', ahead: 0 },
]

const facts = (index: number) => ({
  changes: Array.from({ length: index % 4 }, (_, one) =>
    seen(index + one * 7, index % 5 === 0 ? nth(['merged', 'closed'], one) : undefined),
  ),
  merged: MERGED.slice(index % 4, (index % 4) + (index % 3)),
  unmerged: nth([0, 0, 0, 1, 2], index),
  unshipped: nth([0, 0, 1, 0, 4, 0, 0], index),
  shipping: index % 3 === 0,
})

describe('what an agent is told of the project’s tasks, as the Rust says it', () => {
  it('of a task’s pull requests', () => {
    const { vector, kept } = vectors(at('pullRequestWords'))
    for (let index = 0; index < 240; index += 1) {
      const given = facts(index)
      const read = given as unknown as PullRequestFacts
      const said = { list: listWords(read), section: sectionWords(read), finished: finishedBy(read) !== null }
      vector(`pull requests ${index}`, given, said)
    }
    kept()
  })

  it('of what a search found', () => {
    const { vector, kept } = vectors(at('foundWords'))
    const phases = ['drafting', 'planned', 'held', 'running', 'waiting', 'ready', 'kept', 'stopped', 'settled', 'settled'] as const
    const matched = [
      null,
      [
        { text: ' of  the\n', hit: false },
        { text: 'retry', hit: true },
        { text: '\u00a0thing ', hit: false },
      ],
      [],
    ]
    const tasks = phases.map((phase, index) => ({
      taskId: `task_${index}`,
      threadId: `thr_${index}`,
      projectId: 'prj_1',
      title: nth(['Retry', 'Zażółć “gęślą”'], index),
      slug: `retry-${index}`,
      phase,
      state: index === 9 ? 'abandoned' : 'done',
      pullRequest: nth([null, '#12'], index),
      changedAt: '2026-10-01T10:00:00.000Z',
      matched: nth(matched, index),
    }))
    const more = { task_1: '  Works in a worktree.', task_8: '  No folder here.' } as Readonly<Record<string, string>>
    for (const [name, found, asides] of [
      ['none', [], []],
      ['all', tasks, []],
      ['asides', tasks, tasks.map((task) => task.taskId)],
      ['one', tasks.slice(3, 4), []],
    ] as const)
      vector(
        name,
        { text: ' retry\n', found, more, asides },
        foundWords(' retry\n', found as unknown as ReadonlyArray<FoundTask>, (task) => more[task.taskId], new Set(asides)),
      )
    kept()
  })

  /** Answers each query by what it reads from: nothing of a store is asked. */
  const store = (answers: ReadonlyArray<readonly [from: string, rows: ReadonlyArray<object>]>) => {
    const sql = (strings: TemplateStringsArray) => Effect.succeed(answers.find(([from]) => strings.join('?').includes(from))?.[1] ?? [])
    return Object.assign(sql, { in: () => null }) as unknown as SqlClient.SqlClient
  }

  it.effect('of what it waits for of the person’s checkout', () =>
    Effect.gen(function* () {
      const { vector, kept } = vectors(at('checkoutWaits'))
      const files = (count: number) => Array.from({ length: count }, (_, index) => `src/${index}.ts`)
      const ask = { holdup: 'changes', repository: 'app', branch: 'main', base: 'main', files: files(2) }
      const asks: ReadonlyArray<object> = [
        ask,
        { ...ask, branch: null, files: files(1) },
        { ...ask, files: files(5) },
        { ...ask, files: files(6) },
        { ...ask, files: [] },
        ...['merge', 'rebase', 'cherry-pick', 'revert', 'am', 'a newer one'].map((midway) => ({
          ...ask,
          midway,
          files: files(midway.length % 3),
        })),
        { ...ask, midway: 'rebase', branch: null, files: files(7) },
        { ...ask, holdup: 'branch', branch: 'theirs', files: [] },
        { ...ask, holdup: 'branch', branch: null, files: [] },
      ]
      const changes = { why: 'changes', repository: 'app' }
      const waits: ReadonlyArray<object | null> = [
        null,
        { why: 'taken', repository: 'app', by: { taskId: 'task_1', title: 'Add a retry' } },
        changes,
        ...['merge', 'am', 'unknown'].map((midway) => ({ ...changes, midway })),
        ...[0, 1, 2, 3, 4, 9].map((count) => ({ ...changes, overwrites: files(count) })),
        { why: 'something newer', repository: 'app' },
      ]
      const said = (calls: ReadonlyArray<object>, held: ReadonlyArray<object>) =>
        checkoutWaitWords('task_1').pipe(
          Effect.provideService(
            SqlClient.SqlClient,
            store([
              ["kind = 'checkout'", calls],
              ["hold_reason = 'checkout'", held],
            ]),
          ),
        )
      for (const [index, one] of asks.entries()) vector(`asked ${index}`, { ask: one }, yield* said([{ payload: JSON.stringify(one) }], []))
      for (const [index, one] of waits.entries())
        vector(`waits ${index}`, { waits: one }, yield* said([], one === null ? [] : [{ output: JSON.stringify({ waits: one }) }]))
      kept()
    }),
  )

  it.effect('of what it waits for in Up next', () =>
    Effect.gen(function* () {
      const { vector, kept } = vectors(at('upNextWords'))
      const agent = (taskId: string, more: Partial<Holder> = {}): Holder => ({
        taskId,
        threadId: null,
        kept: false,
        reason: 'turn',
        ...more,
      })
      const left = { ended: null, name: null, label: 'bun dev', command: 'cd app && bun dev' }
      const holders: ReadonlyArray<Holder> = [
        { ...agent('task_b'), threadId: 'thr_b', kept: true, reason: 'background' },
        agent('task_a'),
        agent('task_a', { review: true, reason: 'starting' }),
        agent('task_c', { helper: 'thr_helper' }),
        { ...agent('task_nameless'), kept: true, reason: 'background' },
      ]
      const cases = Array.from({ length: 128 }, (_, index) => ({
        nth: nth([0, 1, 4, null], index),
        offline: index % 11 === 0,
        atOnce: nth([1, 2, 3], index),
        configured: 3,
        held: nth([null, null, 'memory', null, 'cpu'], index),
        holders: holders.slice(index % 6, (index % 6) + (index % 4)),
        automated: nth([[], ['task_waits'], ['task_a'], ['task_waits', 'task_a', 'task_b']], Math.floor(index / 4)),
        left: nth([[], [left], [{ ...left, name: 'The dev server' }, left, { ...left, ended: { at: '', code: 0 } }]], index),
        slugs: { task_a: 'add-a-retry', task_b: 'the-server', task_c: 'help' },
        // The worker it waits for, in the last of them: its number, whether it updates, and what an older release holds.
        ...(index < 96
          ? {}
          : {
              worker: {
                running: nth([[], ['task_a'], ['task_a', 'task_c']], index),
                atOnce: nth([1, 2], index),
                sideBySide: index % 3 !== 0,
                ...(index % 7 === 0 ? { updating: true } : {}),
                ...(index % 3 === 0 ? { holds: nth(['task_c', null, 'task_waits', 'task_nameless'], index) } : {}),
              },
            }),
      }))
      const base = {} as Busy['Service']
      for (const [index, given] of cases.entries()) {
        const line = given.nth === null ? [] : [...Array.from({ length: given.nth }, (_, one) => `task_${one}`), 'task_waits']
        const said = yield* upNextWords({ id: 'task_waits', projectId: 'prj_1' }).pipe(
          Effect.provideService(Busy, {
            ...base,
            order: Effect.succeed([{ taskId: 'task_waits', line: true }]),
            now: Effect.succeed({
              busy: given.holders.length,
              atOnce: given.atOnce,
              configured: given.configured,
              offline: given.offline,
              holders: given.worker === undefined ? given.holders : given.holders.map((holder) => ({ ...holder, workerId: 'wrk_a' })),
            }),
            line: () => Effect.succeed({ continuing: [], tasks: line, order: line, reordered: false }),
            waitsForWorker: Effect.succeed(new Map(given.worker === undefined ? [] : [['task_waits', 'wrk_a']])),
            workers: Effect.succeed(
              new Map(given.worker === undefined ? [] : [['wrk_a', { ...given.worker, atOnce: { count: given.worker.atOnce } }]]),
            ),
            held: Effect.succeed(new Map(given.held === null ? [] : [['task_waits', given.held]])),
          } as unknown as Busy['Service']),
          Effect.provideService(Sessions, {
            running: () => Effect.succeed(Option.some({ background: given.left })),
          } as unknown as Sessions['Service']),
          Effect.provideService(RuntimeConfig, {
            workers: { enrolled: () => [{ workerId: 'wrk_a', name: 'The big one' }] },
          } as unknown as RuntimeConfig['Service']),
          Effect.provideService(
            SqlClient.SqlClient,
            store([
              ['automation_occurrences', given.automated.map((taskId) => ({ taskId }))],
              ['SELECT id, slug', Object.entries(given.slugs).map(([id, slug]) => ({ id, slug }))],
            ]),
          ),
        )
        vector(`up next ${index}`, given, said)
      }
      kept()
    }),
  )
})
