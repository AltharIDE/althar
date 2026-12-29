import { join } from 'node:path'

import { updateScreenshots, viewOf, type PictureReport, type ScreenshotNow } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'

import { checksWentOf, heardOf, reviewAsked } from '../../../packages/runtime/src/read/queries/checksWent'
import { graphOf, type RunRows, type StepRow } from '../../../packages/runtime/src/read/queries/graph'
import { atListPrices, boundingReadings, spentOf, tookOf } from '../../../packages/runtime/src/read/usage/spending'
import { standingOf } from '../../../packages/runtime/src/workflow/pullRequests/screenshotsComment'
import {
  beforeShipReviewStep,
  changedWords,
  smallChangeOf,
  smallChangeSkips,
} from '../../../packages/runtime/src/workflow/reviews/smallChange'
import { approvalShort, routeOf, shipUnderWayOf } from '../../../packages/runtime/src/workflow/runs/shipRoute'

/*
 * What a thread says of its task, worked out from what was read of it, held where the Rust works it out itself
 * (`apps/runtime/crates/read/src/thread/vectors.rs`): `ALTHAR_WRITE_VECTORS=1` writes them.
 */

const at = (name: string) => join(import.meta.dirname, '../crates/read/tests/vectors', `${name}.json`)

/** The nth of a list, round and round: each case takes its own step through every list, so they meet in many ways. */
const nth = <A>(from: ReadonlyArray<A>, index: number): A => from[index % from.length] as A

/** The same one after another, that a run of the test always gives: a number under `below`. */
const dice = (seed: number) => {
  let kept = seed
  return (below: number) => {
    kept = (kept * 1103515245 + 12345) % 2147483648
    return Math.floor((kept / 2147483648) * below)
  }
}

const time = (minutes: number) => new Date(Date.UTC(2026, 10, 2, 9, minutes)).toISOString()

describe('writes the vectors the Rust read layer is held to', () => {
  it('of a small change', () => {
    const { vector, kept } = vectors(at('smallChanges'))
    const lead = { key: 'implement', agentId: 'claude', model: null, skipped: false }
    const review = { key: 'review', agentId: 'codex', model: 'gpt', skipped: false }
    const steps = [
      [lead],
      [lead, review],
      [{ ...lead, skipped: true }, lead, { ...review, skipped: true }, review],
      [{ ...lead, skipped: true }],
      [null, 'implement', { key: 'other' }, { key: 'implement' }],
      'implement',
      undefined,
    ]
    const says = [
      {},
      { smallChange: true },
      { smallChange: false, reviewAfterMerge: true },
      { reviewAfterMerge: true },
      { smallChange: true, reviewAfterMerge: true },
      { smallChange: null, reviewAfterMerge: true },
      { smallChange: 'true' },
    ]
    for (const [one, own] of steps.entries())
      for (const [other, said] of says.entries()) {
        const parameters = JSON.stringify({ steps: own, ...said })
        const found = smallChangeOf(parameters)
        const skips = (['none', 'major', 'all'] as const).map((holds) =>
          found === undefined ? null : smallChangeSkips(found.review, holds, found.afterMerge),
        )
        vector(`plan ${one} ${other}`, { parameters }, { found: found ?? null, skips })
      }
    for (const parameters of [null, '', '[]', 'null', '7', '{"steps":'])
      vector(`plan as ${JSON.stringify(parameters)}`, { parameters }, { found: null })
    const files = [
      [],
      [{ path: 'src/a.ts', add: 1, del: 0 }],
      [
        { path: 'a', add: 1, del: 0 },
        { path: 'b', add: 0, del: 3 },
      ],
    ]
    let index = 0
    for (const own of files)
      for (const additions of [null, 0, 1, 12])
        for (const deletions of [null, 0, 1, 30])
          for (const changedFiles of [null, 0, 1, 4]) {
            const size = { files: own, additions, deletions, changedFiles }
            vector(`size ${index++}`, { size }, changedWords(size))
          }
    const states = ['admitted', 'running', 'held', 'waiting_attention', 'failed', 'cancelled', 'cancelling', 'succeeded', 'superseded']
    vector('pass none', { pass: null }, beforeShipReviewStep(undefined))
    for (const state of states)
      for (const verdict of [null, 'approve'])
        for (const skipped of [null, 0, 1]) {
          const pass = { state, endedAt: verdict === null ? null : time(3), verdict, skipped }
          vector(`pass ${state} ${verdict} ${skipped}`, { pass }, beforeShipReviewStep(pass))
        }
    kept()
  })

  it('of how a pull request went', () => {
    const { vector, kept } = vectors(at('checksWent'))
    const heads = ['aaa', 'bbb', 'ccc']
    for (let index = 0; index < 160; index += 1) {
      const roll = dice(index + 1)
      const notes = Array.from({ length: 1 + roll(12) }, (_, place) => {
        // Heads come in their order, mostly.
        const sha = roll(9) === 0 ? nth(heads, roll(3)) : nth(heads, Math.floor(place / 4))
        const payload = [
          { sha },
          { sha, outcome: 'passed' },
          { sha, outcome: 'failed', failed: roll(2) },
          { sha, outcome: 'failed' },
          { sha, outcome: 'passed', failed: 0 },
          { sha, outcome: 'cancelled', failed: null },
          { sha, author: nth(['ana', 'bo'], roll(2)), verdict: nth(['approved', 'changes_requested', 'commented'], roll(3)) },
          { sha: null, author: 'ana', verdict: 'changes_requested' },
          { sha: 7, outcome: 'passed' },
        ][roll(9)]
        const kind =
          payload !== undefined && 'author' in payload
            ? 'review'
            : nth(['checks', 'checks', 'checks', 'pushed', 'checks_running', 'merged'], roll(6))
        return { kind, payload: JSON.stringify(payload), at: time(place * 3) }
      })
      const asked = Array.from({ length: roll(3) }, () => time(roll(40) - 2))
      const head = nth([...heads, null], roll(4))
      const heard = notes.flatMap((note) => heardOf(note.kind, note.payload, note.at) ?? [])
      vector(`went ${index}`, { notes, asked, head }, { heard: heard.length, went: checksWentOf(heard, asked, head) ?? null })
    }
    const reports = [
      { verdict: 'changes_requested', findings: [{}] },
      { verdict: 'changes_requested', findings: [] },
      { verdict: 'changes_requested' },
      { verdict: 'approve', findings: [{}] },
      { verdict: 'changes_requested', findings: [{}], afterMerge: { url: 'u', words: 'w', kept: false } },
      { verdict: 'changes_requested', findings: [{}], afterMerge: null },
      { verdict: 'changes_requested', findings: {} },
      { verdict: 7, findings: [{}] },
      [],
    ]
    for (const [index, report] of reports.entries()) {
      const content = JSON.stringify(report)
      vector(`report ${index}`, { content }, reviewAsked(content))
    }
    kept()
  })

  it('of a task’s rounds', () => {
    const { vector, kept } = vectors(at('graphs'))
    const keys = ['implement', 'review', 'settle', 'publish'] as const
    const states = [
      'admitted',
      'running',
      'verifying',
      'succeeded',
      'waiting_attention',
      'held',
      'failed',
      'cancelled',
      'cancelling',
      'superseded',
    ]
    for (let index = 0; index < 120; index += 1) {
      const roll = dice(index + 7)
      const one = <A>(from: ReadonlyArray<A>) => nth(from, roll(from.length))
      const steps = Array.from({ length: roll(6) }, (_, place): StepRow => ({
        id: `nod_${place}`,
        key: one(keys),
        iteration: roll(3),
        state: one(['pending', 'ready', 'skipped', 'cancelled', 'running']),
        tries: Array.from({ length: roll(4) }, (_, tried) => ({
          state: one(states),
          hold: one([null, 'usage_limit', 'agent_unavailable', 'machine_busy', 'other']),
          agentId: one([null, 'claude', 'codex']),
          model: one([null, 'opus']),
          startedAt: one([null, time(tried)]),
          endedAt: one([null, time(tried + 5)]),
        })),
      }))
      const planned = [
        { key: 'implement' as const, agentId: 'claude', model: one([null, 'opus']), skipped: false },
        { key: 'review' as const, agentId: 'codex', model: null, skipped: one([true, false]) },
      ].slice(0, roll(3))
      const run: RunRows = {
        id: `run_${index}`,
        planId: one([null, 'pln_1']),
        createdAt: time(0),
        endedAt: one([null, null, time(50)]),
        planned,
        publishes: one([true, false]),
        ...(roll(2) === 0 ? { ships: one([true, false]) } : {}),
        began: one([[], ['implement'], ['implement', 'review']]),
        changedAt: one([null, time(9)]),
        said: one([null, { itemId: 'itm_1', text: 'Now the tests' }]) as RunRows['said'],
        steps,
      }
      vector(`round ${index}`, run, graphOf([run])[0])
    }
    kept()
  })

  it('of its screenshots', () => {
    const { vector, kept } = vectors(at('screenshots'))
    const captions = [
      'A1 · One quiet line',
      'A1: quiet',
      'A1 quiet',
      'A1  :x',
      'A1 ',
      'A1  ',
      'A1:',
      'A1 ·',
      'A quiet',
      'A · quiet',
      'Z:x',
      'Today',
      '',
      'a1 · no',
      'B12\u00a0once',
      'B12\u0085once',
      'C3\nmore',
      'C3é x',
      'C3 😀',
    ]
    for (const caption of captions) vector(`named ${JSON.stringify(caption)}`, { caption }, viewOf(caption))
    const digests = ['1'.repeat(64), '2'.repeat(64), '3'.repeat(64)]
    for (let index = 0; index < 90; index += 1) {
      const roll = dice(index + 3)
      const one = <A>(from: ReadonlyArray<A>) => nth(from, roll(from.length))
      const views = ['A1', 'A2', 'B1', 'given', 'gone']
      const some = () => views.filter(() => roll(4) === 0)
      const reports = Array.from({ length: 1 + roll(5) }, (_, place): PictureReport => {
        const evidence = Array.from({ length: roll(4) }, (_, number) => ({
          kind: 'picture',
          caption: one([...captions.slice(0, 12), 'A2 · other', 'B1 there', 'plain words']),
          ...(roll(4) === 0 ? { view: one(['given', ' A1 ', '']) } : {}),
          ...(roll(4) === 0 ? { before: one([true, false]) } : {}),
          ...(roll(5) === 0 ? { option: one([true, false]) } : {}),
          picture:
            roll(6) === 0
              ? null
              : {
                  digest: roll(5) === 0 ? null : one(digests),
                  mediaType: 'image/png',
                  width: 10 + number,
                  height: 20,
                  name: one([null, 'shot.png']),
                },
        })) as unknown as PictureReport['evidence']
        return {
          id: `itm_${place}`,
          sequence: place + 1,
          createdAt: time(place * 10),
          evidence,
          ...(roll(3) === 0 ? { keptViews: [...some(), ...(roll(3) === 0 ? [' A2 '] : [])] } : {}),
          ...(roll(2) === 0
            ? {
                gallery: {
                  mode: one(['patch', 'replace'] as const),
                  ...(roll(2) === 0 ? { remove: some() } : {}),
                  ...(roll(2) === 0 ? { invalidate: some() } : {}),
                },
              }
            : {}),
        }
      })
      const options = { change: one([true, false]), since: one([null, time(15)]) }
      let shown: ReadonlyArray<ScreenshotNow> = []
      const after = reports.map((report) => (shown = updateScreenshots(shown, report, options)))
      const posted = shown
        .filter(() => roll(4) !== 0)
        .map((shot) => ({
          key: shot.key,
          caption: one([shot.caption, `${shot.caption} · Reported ${shot.reportedAt}`]),
          digest: one([shot.picture.digest ?? digests[0]!, shot.picture.digest ?? digests[0]!, digests[1]!]),
          url: one(['https://example.com/p.png', 'https://example.com/p.png', '']),
          ...(roll(3) === 0 ? { note: 'Too big to post' } : {}),
          head: one([null, 'aaa']),
        }))
      if (roll(4) === 0) posted.push({ key: 'gone', caption: 'gone', digest: digests[2]!, url: 'https://example.com/g.png', head: null })
      const row = {
        commentId: one([null, '7']),
        commentUrl: one([null, 'https://example.com/7']),
        shown: posted,
        earlier: [],
        leftOut: ['gone', ...shown.map((shot) => shot.key)].filter(() => roll(4) === 0),
        uploads: {},
        postedAt: null,
        failed: one([null, null, 'It was refused']),
        updatedAt: time(0),
      }
      const own = roll(5) === 0 ? undefined : row
      const synced = one([true, false])
      vector(`shots ${index}`, { reports, options, kept: own ?? null, synced }, { after, standing: standingOf(shown, own, synced) })
    }
    kept()
  })

  it('of a Ship’s route', () => {
    const { vector, kept } = vectors(at('shipRoutes'))
    const chosen = [undefined, { review: true, far: 'merge' }, { review: false, far: 'push' }, { review: true, far: 'ready' }] as const
    for (const [index, own] of chosen.entries())
      for (const reviewable of [true, false])
        for (const end of [undefined, null, 'ready', 'draft', 'none'])
          for (const short of [true, false]) {
            const input = { chosen: own, reviewable, end, approvalShort: short }
            vector(`route ${index} ${reviewable} ${end} ${short}`, { route: input }, routeOf(input))
          }
    const needs = [
      [],
      [{ kind: 'approvals', state: 'waiting', have: 1, need: 2 }],
      [{ kind: 'approvals', state: 'waiting', have: 2, need: 2 }],
      [{ kind: 'approvals', state: 'waiting', need: 1 }],
      [{ kind: 'approvals', state: 'unmet' }],
      [{ kind: 'approvals', state: 'met' }],
      [
        { kind: 'conversations', state: 'unmet', need: 3 },
        { kind: 'approvals', state: 'waiting' },
      ],
    ]
    for (const [index, own] of needs.entries()) vector(`short ${index}`, { needs: own }, approvalShort(own))
    const steps = [
      [],
      [{ key: 'implement' }, { key: 'review' }],
      [{ key: 'review', skipped: true }],
      [{ key: 'review', skipped: 'no' }],
      [{ skipped: true }],
      undefined,
    ]
    const ships = [
      {},
      { merges: true },
      { route: { review: false, far: 'merge' }, at: 'merge', waiting: ['test'] },
      { route: { review: true, far: 'ready' }, at: 'ready' },
      { at: 'merge' },
      { at: 'push' },
      { reviewOnly: true },
      { reviewOnly: false, merges: false },
      { route: { review: 'yes', far: 'merge' } },
      { route: null },
      { waiting: [7] },
      null,
      undefined,
    ]
    const says = [{}, { end: 'ready' }, { end: null, reviewAfterMerge: true }, { end: 7 }]
    for (const [one, own] of steps.entries())
      for (const [other, ship] of ships.entries())
        for (const [last, said] of says.entries()) {
          const parameters = JSON.stringify({ steps: own, ships: ship, ...said })
          const step = nth([null, 'implement', 'review', 'settle', 'publish'], one + other + last)
          vector(`under way ${one} ${other} ${last}`, { parameters, step }, shipUnderWayOf(parameters, step) ?? null)
        }
    kept()
  })

  it('of what turns used', () => {
    const { vector, kept } = vectors(at('spending'))
    const minutes = (count: number) => count * 60_000
    const start = Date.UTC(2026, 10, 2, 9)
    for (let index = 0; index < 160; index += 1) {
      const roll = dice(index + 11)
      const one = <A>(from: ReadonlyArray<A>) => nth(from, roll(from.length))
      let when = start
      let used = roll(40)
      let resets = start + minutes(60 * 24 * 3)
      const readings = Array.from({ length: roll(8) }, () => {
        when += minutes(one([1, 5, 20, 31, 90, 600]))
        const turned = roll(6) === 0
        used = turned ? roll(6) : Math.max(0, Math.min(100, used + roll(9) - 1))
        if (turned) resets += minutes(60 * 24 * 7)
        const resetsAt = roll(5) === 0 ? null : new Date(resets + one([0, 23, -133, minutes(60 * 3), -minutes(60 * 24 * 9)])).toISOString()
        return { at: when, usedPercent: used, resetsAt: roll(20) === 0 ? 'soon' : resetsAt }
      })
      const turns = Array.from({ length: roll(6) }, () => {
        const from = start + minutes(roll(400))
        return { from, to: from + minutes(roll(60)), tokens: roll(3) === 0 ? 0 : roll(90_000), ours: roll(2) === 0 }
      })
      const [from, to] = [start + minutes(roll(200)), start + minutes(200 + roll(400))]
      vector(
        `took ${index}`,
        { readings, turns, from, to },
        { took: tookOf(readings, turns), bounding: boundingReadings(readings, from, to).length },
      )
    }
    const usages = [
      null,
      '',
      '7',
      'null',
      JSON.stringify({ inputTokens: 1200, outputTokens: 340, thoughtTokens: 12, cachedReadTokens: 90_000, cachedWriteTokens: 800 }),
      JSON.stringify({ inputTokens: 'many', outputTokens: 340 }),
      JSON.stringify({ totalTokens: 7 }),
    ]
    const prices = [null, { input: 3, output: 15 }, { input: 1.25, output: 10, cacheRead: 0.125 }]
    // `null` reads as no usage in the Rust, where the TypeScript's read of it throws and the thread says no usage at all.
    for (const [one, usage] of usages.entries())
      if (usage !== 'null')
        for (const [other, price] of prices.entries()) vector(`price ${one} ${other}`, { usage, price }, atListPrices(usage, price))
    const sessions = [
      [],
      [{ said: 0.5, turns: [] }],
      [
        { said: 0.5, turns: [] },
        { said: null, turns: [0.1, 0.2] },
      ],
      [
        { said: null, turns: [0.1, null] },
        { said: 0.5, turns: [] },
      ],
      [{ said: null, turns: [] }],
    ]
    for (const [index, own] of sessions.entries()) vector(`spent ${index}`, { sessions: own }, spentOf(own))
    kept()
  })
})
