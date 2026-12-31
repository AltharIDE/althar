import { join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'

import { type NudgeCopy, nudgeCopyWire, nudgeWords } from '../../../packages/contracts/src/attention/nudgeCopy'
import { READY_WORDS, readyKindOf, waitingCount, waitingOn } from '../../../packages/contracts/src/attention/waiting'
import { seeded } from '../../../packages/runtime/tests/kit/git/vectors/hostile'

/*
 * What a notification says, held where the Rust works it out itself: which word a ready task is in and what waits on the
 * person (`apps/runtime/crates/read/src/nudge_vectors.rs`), and each sentence as the person and the wire read it
 * (`apps/runtime/crates/api/src/attention.rs`). `ALTHAR_WRITE_VECTORS=1` writes them.
 */

const at = (crate: string, name: string) => join(import.meta.dirname, '../crates', crate, 'tests/vectors', `${name}.json`)

const { pick } = seeded(20_261_231)
const maybe = <A>(value: A): A | undefined => (pick([true, false, false, false]) ? value : undefined)

const ran = (name: string, state: string) => ({ name, state, summary: null })
const checks = (...list: ReadonlyArray<ReturnType<typeof ran>>) => {
  const of = (...states: ReadonlyArray<string>) => list.filter((one) => states.includes(one.state))
  const [failed, running] = [of('failed'), of('running', 'queued')]
  return {
    outcome: failed.length > 0 ? 'failed' : running.length > 0 ? 'running' : list.length === 0 ? 'none' : 'passed',
    passed: of('passed').length,
    failed: failed.length,
    running: running.length,
    total: list.length,
    failing: failed.map((one) => one.name),
    list,
  }
}
const CHECKS = [
  null,
  checks(),
  checks(ran('test', 'passed')),
  checks(ran('test', 'running'), ran('lint', 'passed')),
  checks(ran('test', 'queued')),
  checks(ran('test', 'failed'), ran('build', 'running')),
  checks(ran('test', 'cancelled'), ran('lint', 'passed')),
  checks(ran('test', 'cancelled'), ran('lint', 'running')),
]
const PUSHING = [
  undefined,
  undefined,
  { held: null },
  { held: 'It was refused.' },
  { held: null, ship: true },
  { held: 'Held', ship: true },
]
const NEEDS = [
  undefined,
  undefined,
  [{ kind: 'checks', state: 'unmet', have: 0, need: 1, required: ['test'] }],
  [{ kind: 'checks', state: 'unmet', have: 0, need: 1, required: ['lint'] }],
  [{ kind: 'checks', state: 'met', required: [] }],
  [{ kind: 'conflicts', state: 'unmet' }],
]

/** What of a change bears on it: the Rust's test gives it the rest a card has. */
const change = () => {
  return {
    state: pick(['open', 'open', 'open', 'open', 'merged', 'closed']),
    draft: pick([true, false]),
    checks: pick(CHECKS),
    target: pick(['main', null]),
    conflicts: pick([true, false, false, null]),
    head: pick(['abc', 'def', null]),
    localHead: pick(['abc', 'abc', null]),
    unpushed: pick([0, 0, 1, 3]),
    diverged: pick([null, null, null, null, { kind: 'rewritten', local: 1, onPullRequest: 2 }]),
    queued: maybe(true),
    pushing: pick(PUSHING),
    needs: pick(NEEDS),
  }
}

const reviewing = () => ({
  author: 'ana',
  number: 12,
  posted: pick([null, { at: '2026-11-12T09:00:00.000Z', url: 'https://github.com/acme/app/pull/12#review' }]),
  waiting: pick([undefined, true, false]),
})

const RARELY = Array.from({ length: 11 }, () => undefined)

const ready = () => {
  const kind = pick(['change', 'change', 'change', 'change', 'change', 'plain', 'review'])
  return {
    kind,
    change: pick([null, true, true, true, true]) === null ? null : change(),
    ...(kind === 'review' ? { reviewing: reviewing() } : {}),
    afterMerge: pick([
      ...Array.from({ length: 24 }, () => undefined),
      { state: 'found', findings: 3, url: 'https://github.com/acme/app/pull/9', words: '' },
      { state: 'running', findings: 0, url: 'https://github.com/acme/app/pull/9', words: '' },
    ]),
    notInWorkspace: pick([...RARELY, 'a worker']),
    held: pick([...RARELY, { commits: 2, since: '2026-11-12T09:00:00.000Z' }]),
    unshipped: pick([undefined, undefined, null, { commits: 2, add: 3, del: 1 }]),
    replied: maybe('2026-11-12T09:00:00.000Z'),
    handedBack: pick([...RARELY, 'src/app.ts']),
    conflictUnsent: pick([...RARELY, 'No agent is on.']),
    nothingBuilt: pick([undefined, undefined, undefined, undefined, false, true]),
  }
}

const PHASES = ['waiting', 'stopped', 'ready', 'planned', 'held', 'running', 'settled'] as const
const task = (_: unknown, index: number) => ({
  taskId: `t${index}`,
  phase: pick(PHASES),
  change: pick([null, null, { ...change(), state: 'open', queued: pick([true, false]) }]),
  scratch: maybe(true),
  issues: maybe({ drafts: pick([0, 2]), changes: pick([0, 1]) }),
  waitsFor: maybe([
    { taskId: 'gone', threadId: 'thread', title: 'Fix the bar', slug: 'fix-the-bar', stands: pick(['working', 'abandoned']) },
  ]),
})
const call = (_: unknown, index: number) => ({
  id: `c${index}`,
  taskId: pick([null, 't0', 't1', 't2', 't3', 't9']),
  createdAt: `2026-11-12T0${pick([1, 2, 3])}:00:00.000Z`,
})

const COPIES: ReadonlyArray<NudgeCopy> = [
  ...(['implement', 'review', 'settle', 'publish'] as const).flatMap((step) => [
    { key: 'usage', agent: 'Codex', step } as const,
    { key: 'stuck', step } as const,
  ]),
  { key: 'waiting', asked: 'Which branch?' },
  { key: 'waiting', asked: '' },
  ...[0, 1, 2].flatMap((more) => ['Which one?', ''].map((asked) => ({ key: 'question', asked, more }) as const)),
  { key: 'command', program: 'vercel deploy' },
  { key: 'reason', reason: '' },
  { key: 'reason', reason: 'Writes outside its folder' },
  ...[0, 1, 3].flatMap((drafts) => [0, 1, 2].map((changes) => ({ key: 'issues', drafts, changes }) as const)),
  { key: 'abandoned', title: 'Fix the bar' },
  { key: 'abandoned' },
  { key: 'ready', said: 'Did it.' },
  { key: 'ready', said: '' },
  { key: 'drafted', number: 12, author: 'ana' },
  ...READY_WORDS.map((key) => ({ key: 'word', word: key === 'found' ? { key, findings: 3 } : { key } }) as const),
  { key: 'word', word: { key: 'found', findings: 1 } },
]

describe('What a notification says, kept as vectors for the Rust', () => {
  it('names a ready task’s word', () => {
    const { vector, kept } = vectors(at('read', 'readyWords'))
    for (let index = 0; index < 600; index++) {
      const input = ready()
      vector(`ready ${index}`, input, readyKindOf(input as unknown as Parameters<typeof readyKindOf>[0]))
    }
    kept()
  })

  it('places what waits on the person', () => {
    const { vector, kept } = vectors(at('read', 'waitingOn'))
    for (let index = 0; index < 120; index++) {
      const tasks = Array.from({ length: pick([0, 2, 4, 6]) }, task)
      const calls = Array.from({ length: pick([0, 1, 3, 5]) }, call)
      const on = waitingOn(tasks as unknown as Parameters<typeof waitingOn>[0], calls)
      const ids = (of: ReadonlyArray<{ readonly taskId: string }>) => of.map((one) => one.taskId)
      vector(
        `waiting ${index}`,
        { tasks, calls },
        { issues: ids(on.issues), ready: ids(on.ready), abandoned: ids(on.abandoned), count: waitingCount(on) },
      )
    }
    kept()
  })

  it('says each sentence, and as the wire carries it', () => {
    const { vector, kept } = vectors(at('api', 'nudgeSentences'))
    for (const [index, copy] of COPIES.entries())
      vector(`${index} ${copy.key}`, copy, { body: nudgeWords(copy), copy: nudgeCopyWire(copy) })
    kept()
  })
})
