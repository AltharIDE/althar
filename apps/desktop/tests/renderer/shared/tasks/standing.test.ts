import type { ChecksSummary } from '@althar/contracts'
import { describe, expect, it } from 'vitest'

import {
  doneHere,
  doingWords,
  factsOf,
  isBlocked,
  labelWords,
  nextWords,
  offersMergeWhenGreen,
  shipText,
  standingOf,
} from '../../../../src/renderer/shared/tasks/standing'
import { change } from '../../../fixtures'

/*
 * What stands between a ready change and merging it, as the board's card and
 * the workspace's line say it: each thing in the way, most pressing first, and the
 * one next thing to do.
 */

const checks = (overrides: Partial<ChecksSummary> = {}): ChecksSummary => ({
  outcome: 'passed',
  passed: 2,
  failed: 0,
  running: 0,
  total: 2,
  failing: [],
  list: [
    { name: 'test', state: 'passed', summary: null },
    { name: 'lint', state: 'passed', summary: null },
  ],
  ...overrides,
})

const said = (overrides: Parameters<typeof change>[0]) => factsOf(change(overrides)).map((fact) => [fact.words, fact.tone])

describe('what stands in a change’s way', () => {
  it('puts a branch that has parted from its pull request first, and leaves the next thing to the task', () => {
    const parted = change({
      diverged: { kind: 'rewritten', local: 2, onPullRequest: 1 },
      localHead: 'def456',
      unpushed: 2,
      checks: checks(),
    })
    const standing = standingOf(parted)
    // A plain push would be refused, so the commits not on it aren't offered as one.
    expect(standing.blockers).toEqual([{ kind: 'parted' }])
    expect(standing.next).toBeNull()
    expect(factsOf(parted, standing).map((fact) => [fact.words, fact.icon, fact.tone])).toEqual([
      ['Branch and PR have parted', 'branch', 'warm'],
    ])
  })

  it('counts commits not on the pull request only once the branch’s head here is known', () => {
    expect(standingOf(change({ localHead: null, unpushed: 3, checks: checks() })).blockers).toEqual([])
    expect(said({ localHead: 'def456', unpushed: 1, checks: checks() })).toEqual([['All 2 checks passed', 'ok']])
    expect(said({ localHead: 'def456', unpushed: 4, checks: checks() })).toEqual([['All 2 checks passed', 'ok']])
    expect(standingOf(change({ localHead: 'def456', unpushed: 4, checks: checks() })).next).toEqual({ kind: 'push', commits: 4 })
  })

  it('offers no Push for commits that go up on their own, and says why where Althar held them (ADR-072)', () => {
    // Going up as the lead's turn ends: nothing for the person to push, and nothing accepted until they're on it.
    const going = change({ localHead: 'def456', unpushed: 1, pushing: { held: null }, checks: checks() })
    expect(standingOf(going)).toEqual({ blockers: [{ kind: 'going', commits: 1 }], next: null })
    expect(factsOf(going).map((fact) => [fact.words, fact.icon, fact.tone])).toEqual([['1 commit going up to the PR', 'up', 'live']])
    expect(isBlocked(standingOf(going))).toBe(false)
    const failing = checks({ outcome: 'failed', passed: 1, failed: 1, failing: ['test'] })
    // Failing as they go up, the checks run again on them: nothing to ask of the lead until they're on it.
    expect(standingOf(change({ localHead: 'def456', unpushed: 1, pushing: { held: null }, checks: failing })).next).toBeNull()
    // Held: the person's Push, with why it didn't go up beside it.
    const held = change({ localHead: 'def456', unpushed: 1, pushing: { held: 'Someone else pushed to PR #1' }, checks: checks() })
    expect(standingOf(held).next).toEqual({ kind: 'push', commits: 1 })
    expect(factsOf(held).map((fact) => [fact.words, fact.icon, fact.tone])).toEqual([['Someone else pushed to PR #1', 'up', 'warm']])
    // Where every push is the person's, as before.
    expect(standingOf(change({ localHead: 'def456', unpushed: 1, checks: checks() })).next).toEqual({ kind: 'push', commits: 1 })
  })

  it('offers no Push for commits that wait for Ship, nor says they are going up', () => {
    // Held for Ship, in the lead's turn or not: Ship sends them, after its review, and is offered where the task's hold is.
    const held = change({ localHead: 'def456', unpushed: 2, pushing: { held: 'Held for Ship', ship: true }, checks: checks() })
    expect(standingOf(held)).toEqual({ blockers: [{ kind: 'shipping', commits: 2 }], next: null })
    expect(factsOf(held).map((fact) => [fact.words, fact.icon, fact.tone])).toEqual([['2 commits not shipped', 'up', 'warm']])
    expect(isBlocked(standingOf(held))).toBe(false)
  })

  it('says a conflict with the branch it merges into, by name where it is known, and asks the lead to resolve it', () => {
    const named = change({ conflicts: true, target: 'main', checks: checks() })
    expect(factsOf(named).map((fact) => fact.words)).toEqual(['Conflicts with main'])
    expect(standingOf(named).next).toEqual({ kind: 'resolve' })
    // Seen before Althar kept which branch it merges into.
    expect(said({ conflicts: true, checks: checks() })).toEqual([['Has a merge conflict', 'warm']])
    // Not worked out yet is no conflict.
    expect(standingOf(change({ conflicts: null, checks: checks() })).blockers).toEqual([])
  })

  it('names the one check that failed, or counts them when several did', () => {
    expect(said({})).toEqual([['test failed', 'danger']])
    const two = checks({ outcome: 'failed', passed: 0, failed: 2, failing: ['test', 'lint'] })
    expect(said({ checks: two })).toEqual([['2 checks failed', 'danger']])
    // Failed without a name the host gave.
    expect(said({ checks: checks({ outcome: 'failed', passed: 1, failed: 1, failing: [] }) })).toEqual([['1 check failed', 'danger']])
    expect(standingOf(change({ checks: two })).next).toEqual({ kind: 'fix', failing: ['test', 'lint'] })
  })

  it('waits on checks still running, with nothing to do but wait', () => {
    const running = change({ checks: checks({ outcome: 'running', passed: 1, running: 1, total: 3 }) })
    expect(factsOf(running).map((fact) => [fact.words, fact.icon, fact.tone])).toEqual([
      ['Checks running, 1 of 3 passed', undefined, 'live'],
    ])
    expect(standingOf(running).next).toBeNull()
  })

  it('leaves skipped checks out of the counts', () => {
    const skipped = { name: 'deploy', state: 'skipped', summary: null } as const
    const list = [{ name: 'test', state: 'passed', summary: null } as const, skipped, skipped]
    expect(said({ checks: checks({ passed: 1, total: 3, list }) })).toEqual([['1 check passed', 'ok']])
    const running = change({
      checks: checks({
        outcome: 'running',
        passed: 1,
        running: 1,
        total: 4,
        list: [...list, { name: 'e2e', state: 'running', summary: null }],
      }),
    })
    expect(factsOf(running).map((fact) => fact.words)).toEqual(['Checks running, 1 of 2 passed'])
  })

  it('holds on cancelled checks once the rest are done, as a host holds a merge on one', () => {
    const list = (...names: ReadonlyArray<string>) => names.map((name) => ({ name, state: 'cancelled' as const, summary: null }))
    const one = change({ checks: checks({ passed: 1, list: list('deploy') }) })
    expect(factsOf(one).map((fact) => [fact.words, fact.icon])).toEqual([['deploy cancelled', 'stop']])
    expect(standingOf(one).next).toBeNull()
    expect(said({ checks: checks({ passed: 0, list: list('deploy', 'e2e') }) })).toEqual([['2 checks cancelled', 'warm']])
    // Run again by Althar, they are running before the host shows them so (DEV-173).
    const again = change({ checks: checks({ outcome: 'running', passed: 1, list: list('deploy') }) })
    expect(standingOf(again).blockers.map((one) => one.kind)).toEqual(['running'])
  })

  it('reads what blocks first, then what to do, and offers the push first, as it runs the checks again', () => {
    const many = change({ localHead: 'def456', unpushed: 2, conflicts: true, target: 'main' })
    // The commits are the button's to say; beside a conflict, only that pushing clears it is.
    expect(factsOf(many).map((fact) => fact.words)).toEqual(['The push should resolve the conflict with main', 'test failed'])
    expect(standingOf(many).next).toEqual({ kind: 'push', commits: 2 })
    const running = change({ localHead: 'def456', unpushed: 3, checks: checks({ outcome: 'running', passed: 1, running: 1, total: 3 }) })
    expect(factsOf(running).map((fact) => fact.words)).toEqual(['Checks running, 1 of 3 passed'])
  })

  it('is blocked by a conflict or failed checks, unless pushing is what clears the conflict', () => {
    const blocked = (overrides: Parameters<typeof change>[0]) => isBlocked(standingOf(change(overrides)))
    expect(blocked({ conflicts: true, checks: checks() })).toBe(true)
    expect(blocked({})).toBe(true)
    expect(blocked({ localHead: 'def456', unpushed: 5, conflicts: true, checks: checks() })).toBe(false)
    expect(blocked({ localHead: 'def456', unpushed: 5, checks: checks() })).toBe(false)
    expect(blocked({ checks: checks({ outcome: 'running', passed: 1, running: 1, total: 3 }) })).toBe(false)
  })

  it('says how the checks went where nothing is in the way: green only where every one passed', () => {
    expect(
      factsOf(change({ checks: checks({ passed: 1, total: 1, list: [] }) })).map((fact) => [fact.words, fact.icon, fact.tone]),
    ).toEqual([['1 check passed', 'check', 'ok']])
    expect(said({ checks: checks() })).toEqual([['All 2 checks passed', 'ok']])
    // One skipped: none is in the way, though not all passed.
    expect(said({ checks: checks({ passed: 1, total: 2, list: [] }) })).toEqual([['1 of 2 checks passed', 'quiet']])
    expect(said({ checks: null })).toEqual([['No checks ran', 'quiet']])
    expect(said({ checks: checks({ passed: 0, total: 0, list: [] }) })).toEqual([['No checks ran', 'quiet']])
    expect(standingOf(change({ checks: null })).next).toEqual({ kind: 'merge' })
  })
})

describe('a change whose only failures are optional checks (#1117)', () => {
  const site = checks({
    outcome: 'failed',
    passed: 2,
    failed: 1,
    total: 3,
    failing: ['Workers Builds: althar-site'],
    list: [
      { name: 'check', state: 'passed', summary: null },
      { name: 'test', state: 'passed', summary: null },
      { name: 'Workers Builds: althar-site', state: 'failed', summary: null },
    ],
  })
  const needs = [{ kind: 'checks', state: 'met', have: 2, need: 2, required: ['check', 'test'] }] as const

  it('says the required checks passed and the optional failure quietly, never red', () => {
    const seen = change({ checks: site, needs })
    expect(isBlocked(standingOf(seen))).toBe(false)
    expect(factsOf(seen).map((fact) => [fact.words, fact.icon, fact.tone])).toEqual([
      ['All 2 required checks passed', 'check', 'ok'],
      ['Optional Workers Builds: althar-site failed', undefined, 'quiet'],
    ])
  })

  it('says a skipped required check is met, not passed, beside an optional failure: still ready, still not red', () => {
    const skipped = checks({
      ...site,
      passed: 1,
      list: [
        { name: 'check', state: 'passed', summary: null },
        { name: 'test', state: 'skipped', summary: null },
        { name: 'Workers Builds: althar-site', state: 'failed', summary: null },
      ],
    })
    const seen = change({ checks: skipped, needs })
    expect(isBlocked(standingOf(seen))).toBe(false)
    expect(factsOf(seen).map((fact) => [fact.words, fact.icon, fact.tone])).toEqual([
      ['All 2 required checks met', 'check', 'ok'],
      ['Optional Workers Builds: althar-site failed', undefined, 'quiet'],
    ])
  })

  it('says nothing green while a required check hasn’t reported yet, and counts each required name once', () => {
    // `lint` is required and not yet reported: still to come, not passed.
    const waiting = change({
      checks: site,
      needs: [{ kind: 'checks', state: 'waiting', have: 2, need: 3, who: ['lint'], required: ['check', 'test', 'lint'] }],
    })
    expect(isBlocked(standingOf(waiting))).toBe(false)
    expect(factsOf(waiting).map((fact) => [fact.words, fact.tone])).toEqual([
      ['Checks running, 2 of 3 passed', 'live'],
      ['Optional Workers Builds: althar-site failed', 'quiet'],
    ])
    // Two runs of `test`: still two required checks.
    const twice = checks({ ...site, passed: 3, total: 4, list: [...site.list, { name: 'test', state: 'passed', summary: null }] })
    expect(factsOf(change({ checks: twice, needs }))[0]?.words).toBe('All 2 required checks passed')
  })

  it('still says a required failure in red, the optional one quietly after it', () => {
    const both = change({ checks: checks({ ...site, failed: 2, failing: ['test', 'Workers Builds: althar-site'] }), needs })
    expect(factsOf(both).map((fact) => [fact.words, fact.tone])).toEqual([
      ['test failed', 'danger'],
      ['Optional Workers Builds: althar-site failed', 'quiet'],
    ])
  })
})

describe('the next thing, in words', () => {
  it('keeps Ship and the fix after a merge actionable in place, with their own progress and retry words', () => {
    const ship = { kind: 'ship', commits: 2 } as const
    expect(doneHere(ship)).toBe(true)
    expect(nextWords(ship)).toBe('Ship')
    expect(doingWords(ship)).toBe('Shipping')
    expect(labelWords(ship, 'PR #12')).toBe('Ship 2 commits')
    expect(labelWords(ship, 'PR #12', true)).toBe('Try shipping 2 commits again')
    const fix = { kind: 'fix_after_merge', words: 'PR #12' } as const
    expect(doneHere(fix)).toBe(true)
    expect(nextWords(fix)).toBe('Fix it')
    expect(doingWords(fix)).toBe('Fixing')
    expect(labelWords(fix, 'PR #12')).toBe('The lead fixes them, and its fix goes up as a new pull request after PR #12')
    expect(doneHere({ kind: 'merge' })).toBe(true)
    expect(doneHere({ kind: 'push', commits: 1 })).toBe(true)
    expect(doneHere({ kind: 'resolve' })).toBe(false)
    expect(doneHere({ kind: 'fix', failing: ['test'] })).toBe(false)
  })

  it('promises a review before Ship only where its plan actually has one', () => {
    expect(shipText.hint(1, true)).toBe('Its review reads 1 commit first, then they go up')
    expect(shipText.hint(2, false)).toBe('2 commits go up')
  })

  it('says each next thing as its button does', () => {
    expect(nextWords({ kind: 'merge' })).toBe('Accept and merge')
    expect(nextWords({ kind: 'push', commits: 1 })).toBe('Push 1 commit')
    expect(nextWords({ kind: 'push', commits: 3 })).toBe('Push 3 commits')
    expect(nextWords({ kind: 'resolve' })).toBe('Ask the lead to resolve it')
    expect(nextWords({ kind: 'fix', failing: ['test'] })).toBe('Ask the lead to fix it')
  })

  it('says a push or merge while it is under way', () => {
    expect(doingWords({ kind: 'merge' })).toBe('Merging')
    expect(doingWords({ kind: 'push', commits: 1 })).toBe('Pushing 1 commit')
    expect(doingWords({ kind: 'push', commits: 2 })).toBe('Pushing 2 commits')
  })

  it('names the pull request the button acts on for a screen reader, and that it tries again after it failed', () => {
    expect(labelWords({ kind: 'merge' }, 'PR #12')).toBe('Accept and merge PR #12')
    expect(labelWords({ kind: 'merge' }, 'PR #12', true)).toBe('Try merging PR #12 again')
    expect(labelWords({ kind: 'push', commits: 1 }, 'PR #12')).toBe('Push 1 commit to PR #12')
    expect(labelWords({ kind: 'push', commits: 5 }, 'PR #12')).toBe('Push 5 commits to PR #12')
    expect(labelWords({ kind: 'push', commits: 1 }, 'PR #12', true)).toBe('Try pushing 1 commit to PR #12 again')
    expect(labelWords({ kind: 'push', commits: 5 }, 'PR #12', true)).toBe('Try pushing 5 commits to PR #12 again')
  })
})

describe('where Merge when checks pass is offered', () => {
  const running = change({
    draft: false,
    checks: checks({ outcome: 'running', passed: 1, running: 1, list: [{ name: 'test', state: 'running', summary: null }] }),
  })
  const idle = { merging: null, awaits: false, held: false, waitsOnShip: false }

  it('goes by the pull request alone: a task whose phase isn’t ready still has it where only checks wait', () => {
    // The rule takes no phase, so the card and the parts menu can't differ by it.
    expect(offersMergeWhenGreen(running, idle)).toBe(true)
  })

  it('is held back by a press under way, a hold, commits waiting on Ship or commits not on the pull request', () => {
    expect(offersMergeWhenGreen(running, { ...idle, merging: 'merging' })).toBe(false)
    expect(offersMergeWhenGreen(running, { ...idle, awaits: true })).toBe(false)
    expect(offersMergeWhenGreen(running, { ...idle, held: true })).toBe(false)
    expect(offersMergeWhenGreen(running, { ...idle, waitsOnShip: true })).toBe(false)
    expect(offersMergeWhenGreen({ ...running, unpushed: 1 }, idle)).toBe(false)
  })

  it('is not offered once its checks pass or one fails', () => {
    expect(offersMergeWhenGreen(change({ checks: checks() }), idle)).toBe(false)
  })
})
