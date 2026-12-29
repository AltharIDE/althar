import type { ChangeSummary } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'

import {
  type CardChange,
  carriesMerge,
  type ErrandRecord,
  errandCardLines,
  LINE_MOST,
  mergeGoes,
  notMergedWords,
  oneLine,
  plainText,
} from '../../../src/connections/errands/errandWords'

const URL = 'https://github.com/AltharIDE/althar/pull/773'
/** The merge the person asked for on a board card that showed its raw record. */
const merge = (over: Partial<ErrandRecord> = {}): ErrandRecord => ({
  tool: 'merge_pull_request',
  target: URL,
  paused: false,
  waits: [
    { kind: 'merge_queue', target: 'AltharIDE/althar main' },
    { kind: 'checks', target: '9b50d2c41e0f' },
  ],
  ...over,
})
const change = (over: Partial<CardChange> = {}): CardChange => ({
  url: URL,
  short: '#773',
  state: 'open',
  checks: { outcome: 'running' },
  ...over,
})

describe('the card says an errand from what Althar knows', () => {
  it('a merge waiting on its running checks says it merges then, never the address, the repository or the branch', () => {
    const [line] = errandCardLines([merge()], change())
    assert.strictEqual(line, 'Merges once checks pass')
  })

  it('a merge in the merge queue, or train, says so', () => {
    assert.deepStrictEqual(errandCardLines([merge()], change({ queued: true })), ['In the merge queue'])
    // Its steps done, the card's word says it is in the merge queue: the line would only say it again.
    assert.deepStrictEqual(errandCardLines([merge()], change({ queued: true }), { queueShown: true }), [])
    const train = merge({ waits: [{ kind: 'merge_train', target: 'group/app main' }] })
    assert.deepStrictEqual(errandCardLines([train], change({ queued: true })), ['In the merge train'])
  })

  it('green and not queued yet, it is going in; in Althar’s own line, it waits its turn', () => {
    assert.deepStrictEqual(errandCardLines([merge()], change({ checks: { outcome: 'passed' } })), ['Going into the merge queue'])
    const line = merge({
      waits: [
        { kind: 'merge_line', target: 'o/r main' },
        { kind: 'checks', target: 'abc1234' },
      ],
    })
    assert.deepStrictEqual(errandCardLines([line], change({ checks: { outcome: 'passed' } })), ['Merges next'])
    assert.deepStrictEqual(errandCardLines([{ ...line, stands: 'behind' }], change({ checks: { outcome: 'passed' } })), [
      'Waiting its turn to merge',
    ])
  })

  it('a merge now says what it waits on as the line last read it, not the wait it was kept with', () => {
    const now = merge({ waits: [{ kind: 'merge_in_flight', target: 'o/r main' }] })
    // Kept, and not read yet: nothing says another merge is ahead of it.
    assert.deepStrictEqual(errandCardLines([now], change()), ['Merges once checks pass'])
    assert.deepStrictEqual(errandCardLines([{ ...now, stands: 'ahead' }], change()), ['Merges after the merge ahead'])
    // The merge ahead landed; its own checks run now.
    assert.deepStrictEqual(errandCardLines([{ ...now, stands: 'checks' }], change()), ['Merges once checks pass'])
    assert.deepStrictEqual(errandCardLines([{ ...now, stands: 'merging' }], change({ checks: { outcome: 'passed' } })), ['Merging'])
    assert.deepStrictEqual(errandCardLines([{ ...now, stands: 'settle' }], change()), [])
  })

  it('a conflicting merge says it waits on the conflict, not on checks', () => {
    assert.deepStrictEqual(errandCardLines([merge({ stands: 'conflict' })], change({ checks: { outcome: 'passed' } })), [
      'Merges once its conflict is settled',
    ])
    // Not read by the line yet, the pull request's own conflict says it.
    assert.deepStrictEqual(errandCardLines([merge()], change({ conflicts: true })), ['Merges once its conflict is settled'])
    assert.deepStrictEqual(errandCardLines([merge({ stands: 'stuck' })], change()), ['Can’t bring its branch up to date'])
  })

  it('a held merge says why, in a few plain words', () => {
    assert.deepStrictEqual(errandCardLines([merge({ paused: true })], change()), ['Merge on hold'])
    const objection = merge({ paused: true, reason: 'octocat asked for changes on #773 after the person asked.' })
    assert.deepStrictEqual(errandCardLines([objection], change()), ['On hold: octocat asked for changes on it after…'])
    const draft = merge({ paused: true, reason: '#773 went back to a draft after the person asked.' })
    assert.deepStrictEqual(errandCardLines([draft], change()), ['On hold: it went back to a draft after you asked'])
    const left = merge({ paused: true, reason: 'Taken out of the merge line with leave_queue: it goes back in on the person’s word.' })
    assert.deepStrictEqual(errandCardLines([left], change()), ['On hold: taken out of the merge line'])
    const url = merge({ paused: true, reason: `Wait for ${URL} to be reviewed` })
    assert.deepStrictEqual(errandCardLines([url], change()), ['On hold: wait for it to be reviewed'])
  })

  it('says nothing for a pull request that merged or closed, where the chip says it all', () => {
    assert.deepStrictEqual(errandCardLines([merge()], change({ state: 'merged' })), [])
  })

  it('names another pull request short, and says the same line once', () => {
    const other = merge({ target: 'https://github.com/AltharIDE/althar/pull/801' })
    assert.deepStrictEqual(errandCardLines([other, other], change()), ['Merges #801 once checks pass'])
    const mr = merge({ target: 'https://gitlab.com/group/app/-/merge_requests/12' })
    assert.deepStrictEqual(errandCardLines([mr], null), ['Merges !12 once checks pass'])
  })

  it('says one line at most: its merge, before another’s and before the step kept after', () => {
    const tag: ErrandRecord = {
      tool: 'push_tag',
      target: 'AltharIDE/althar tag v0.9.0',
      paused: false,
      request: { tag: 'v0.9.0' },
      waits: [{ kind: 'task_merged', target: 'retry-refunds' }],
    }
    const other = merge({ target: 'https://github.com/AltharIDE/althar/pull/801' })
    assert.deepStrictEqual(errandCardLines([tag, other, merge()], change()), ['Merges once checks pass'])
    assert.deepStrictEqual(errandCardLines([tag, other], change()), ['Merges #801 once checks pass'])
    assert.deepStrictEqual(errandCardLines([tag], change()), ['Tag v0.9.0 once it’s merged'])
    // Its own merge has nothing to say beside the card's word, and no other line stands in for it.
    assert.deepStrictEqual(errandCardLines([tag, merge()], change({ queued: true }), { queueShown: true }), [])
  })

  it('never says a tool’s name, nor a wait already over', () => {
    const post: ErrandRecord = {
      tool: 'code_host_api',
      target: 'POST /repos/o/r/issues/1/comments',
      paused: false,
      waits: [{ kind: 'checks_passed', target: 'retry-refunds' }],
    }
    assert.deepStrictEqual(errandCardLines([post], change()), [])
    assert.deepStrictEqual(errandCardLines([{ ...post, paused: true }], change()), [])
    const said = { ...post, says: 'Post the release notes' }
    assert.deepStrictEqual(errandCardLines([said], change()), ['Post the release notes once its checks pass'])
    assert.deepStrictEqual(errandCardLines([{ ...said, due: true }], change()), ['Post the release notes next'])
    assert.deepStrictEqual(errandCardLines([{ ...said, paused: true }], change()), ['Post the release notes on hold'])
    assert.deepStrictEqual(errandCardLines([{ ...said, waits: [{ kind: 'moon_phase', target: 'x' }] }], change()), [
      'Post the release notes next',
    ])
  })

  it('a merge that can’t go on says why, as the line found it', () => {
    const stuck = merge({ target: 'task:retry-refunds', stands: 'unbound', why: 'Not merged: PR #30 is a draft.' })
    assert.deepStrictEqual(errandCardLines([stuck], change()), ['Not merged: PR #30 is a draft'])
    // Landed, with only its step's turn to come: over.
    assert.deepStrictEqual(errandCardLines([merge({ stands: 'merged' })], change()), [])
  })
})

/** The pull request as the card's full summary has it, for whether a merge is Althar's alone: its checks running. */
const pull = (more: Partial<ChangeSummary> = {}): ChangeSummary => ({
  product: 'github',
  number: 773,
  title: 'A worker run’s preview opens beside',
  url: URL,
  state: 'open',
  draft: false,
  noun: 'pull request',
  short: 'PR',
  prefix: '#',
  repository: 'AltharIDE/althar',
  slug: null,
  additions: null,
  deletions: null,
  changedFiles: null,
  checks: { outcome: 'running', passed: 41, failed: 0, running: 2, total: 43, failing: [], list: [] },
  head: 'abc',
  listening: true,
  localHead: 'abc',
  unpushed: 0,
  diverged: null,
  ...more,
})
const failedCheck = { outcome: 'failed' as const, passed: 42, failed: 1, running: 0, total: 43, failing: ['test'], list: [] }

describe('a merge Althar carries asks nothing of the person', () => {
  // #1381 sat in Needs you as "Checks running · Merges once checks pass": nothing there was the person's.
  it('waiting on checks, however long they run, the queue or its turn, by the pull request or by its task', () => {
    assert.isTrue(carriesMerge([merge()], pull()))
    assert.isTrue(carriesMerge([merge({ stands: 'checks' })], pull()))
    assert.isTrue(carriesMerge([merge({ target: 'task:a-worker-run-s-preview' })], pull()))
    for (const stands of ['queued', 'automerge', 'merging', 'enqueue', 'update', 'behind', 'ahead', 'wait', 'merged'])
      assert.isTrue(carriesMerge([merge({ stands })], pull()), stands)
    // The lead's commits going up on their own are on their way, not the person's.
    assert.isTrue(carriesMerge([merge({ stands: 'checks' })], pull({ localHead: 'def', unpushed: 2, pushing: { held: null } })))
  })

  it('not on hold, red, in conflict, stuck or empty, nor for another pull request, nor one merged', () => {
    assert.isFalse(carriesMerge([merge({ paused: true })], pull()))
    for (const stands of ['red', 'conflict', 'stuck', 'empty', 'settle', 'draft', 'unbound'])
      assert.isFalse(carriesMerge([merge({ stands })], pull()), stands)
    assert.isFalse(carriesMerge([merge({ target: 'https://github.com/AltharIDE/althar/pull/774' })], pull()))
    assert.isFalse(carriesMerge([merge({ tool: 'push_tag' })], pull()))
    assert.isFalse(carriesMerge([merge()], pull({ state: 'merged' })))
    assert.isFalse(carriesMerge([merge()], null))
    assert.isFalse(carriesMerge([], pull()))
  })

  it('never where the pull request has something of the person’s, whatever the line last read', () => {
    // Read or not, the line's last word is older than what the card sees now: until it reads again, the pull request decides.
    for (const stands of [undefined, 'checks', 'queued', 'behind']) {
      const carried = [merge({ stands })]
      assert.isFalse(carriesMerge(carried, pull({ checks: failedCheck })), `${stands} and a failed check`)
      assert.isFalse(carriesMerge(carried, pull({ conflicts: true })), `${stands} and a conflict`)
      assert.isFalse(
        carriesMerge(carried, pull({ diverged: { kind: 'rewritten', local: 1, onPullRequest: 1 } })),
        `${stands} and a parted branch`,
      )
      // A pressed merge is held to the head the person saw: commits only they push would be left off it.
      assert.isFalse(carriesMerge(carried, pull({ localHead: 'def', unpushed: 2 })), `${stands} and commits to push`)
      assert.isFalse(
        carriesMerge(carried, pull({ localHead: 'def', unpushed: 2, pushing: { held: 'Pushed by hand before' } })),
        `${stands} and commits Althar held`,
      )
    }
  })
})

describe('a merge says each place the merge line can read it at', () => {
  const read = (stands: string, over: Partial<ErrandRecord> = {}, card: CardChange | null = change()) =>
    errandCardLines([merge({ stands, ...over })], card)
  const other = { target: 'https://github.com/AltharIDE/althar/pull/801' }

  it('its own pull request goes unnamed', () => {
    assert.deepStrictEqual(read('queued'), ['In the merge queue'])
    assert.deepStrictEqual(read('update'), ['Bringing its branch up to date'])
    assert.deepStrictEqual(read('automerge'), ['Auto-merges once checks pass'])
    assert.deepStrictEqual(read('merge'), ['Merging'])
    assert.deepStrictEqual(read('auto'), ['Merging'])
    assert.deepStrictEqual(read('enqueue'), ['Going into the merge queue'])
    assert.deepStrictEqual(read('empty'), ['No commits to merge'])
    assert.deepStrictEqual(read('red'), ['Merges once checks pass'])
  })

  it('another pull request is named short', () => {
    assert.deepStrictEqual(read('queued', other), ['In the merge queue: #801'])
    assert.deepStrictEqual(read('stuck', other), ['Can’t bring #801’s branch up to date'])
    assert.deepStrictEqual(read('update', other), ['Bringing #801’s branch up to date'])
    assert.deepStrictEqual(read('enqueue', other), ['Going into the merge queue: #801'])
    assert.deepStrictEqual(read('empty', other), ['No commits to merge #801'])
  })

  it('a merge train is said as one', () => {
    const train = { waits: [{ kind: 'merge_train', target: 'group/app main' }] }
    assert.deepStrictEqual(read('enqueue', train), ['Going into the merge train'])
    assert.deepStrictEqual(errandCardLines([merge(train)], change({ checks: { outcome: 'none' } })), ['Going into the merge train'])
    // Another pull request's checks are not the card's: it waits on them.
    const named = { ...train, ...other }
    assert.deepStrictEqual(errandCardLines([merge(named)], change({ checks: { outcome: 'passed' } })), ['Merges #801 once checks pass'])
  })

  it('an unread stand falls back to the pull request, with no checks at all', () => {
    assert.deepStrictEqual(read('wait', {}, change({ checks: null })), ['Merges once checks pass'])
    assert.deepStrictEqual(errandCardLines([merge({ stands: null, waits: [] })], change({ checks: { outcome: 'none' } })), ['Merges next'])
  })

  it('a held merge of another pull request names it, and keeps its number', () => {
    assert.deepStrictEqual(read('queued', { ...other, paused: true }), ['Merge #801 on hold'])
    const held = merge({ ...other, paused: true, reason: '#801 went back to a draft.' })
    assert.deepStrictEqual(errandCardLines([held], change()), ['On hold: #801 went back to a draft'])
    // A reason with nothing plain left says only that it is held.
    assert.deepStrictEqual(errandCardLines([merge({ paused: true, reason: 'https://example.com/x' })], change()), ['Merge on hold'])
  })
})

describe('why a kept merge isn’t going on, beside Merge', () => {
  it('says what the line found, and nothing while it goes on', () => {
    assert.isNull(notMergedWords(merge({ stands: 'checks' }), '#773'))
    assert.isNull(notMergedWords(merge({ tool: 'push_tag', paused: true }), '#773'))
    assert.strictEqual(
      notMergedWords(merge({ stands: 'red', why: 'Not merged: its checks failed.' }), '#773'),
      'Not merged: its checks failed.',
    )
    // What it waits for of its task hasn't come: the task's own steps say where they are.
    assert.isNull(notMergedWords(merge({ due: false }), '#773'))
  })

  it('on hold, says why, its own pull request as “it” and the person as “you”', () => {
    const held = (reason: string | null) => notMergedWords(merge({ paused: true, reason }), '#773')
    assert.strictEqual(held(null), 'Not merged: it’s on hold.')
    assert.strictEqual(held('PR #773 went back to a draft after the person asked.'), 'Not merged: it went back to a draft after you asked.')
    assert.strictEqual(
      held('GitHub refused to merge PR #773: a review is required.'),
      'Not merged: GitHub refused to merge it: a review is required.',
    )
    assert.strictEqual(held('octocat asked for changes on PR #7731.'), 'Not merged: octocat asked for changes on PR #7731.')
  })

  it('one after a merge that is stuck says nothing of its own, and isn’t on its way', () => {
    const after = merge({ blocked: true })
    assert.isNull(notMergedWords(after, '#773'))
    assert.isNull(notMergedWords({ ...after, paused: true, reason: 'GitHub refused to merge PR #5.' }, '#773'))
    assert.isFalse(mergeGoes(after))
    assert.isFalse(carriesMerge([after], pull()))
  })
})

describe('free text at its edges', () => {
  it('cuts a word longer than the line where it must, and says nothing for dots alone', () => {
    assert.strictEqual(oneLine('a supercalifragilisticexpialidocious-word', 10), 'a supercal…')
    assert.strictEqual(plainText('...'), '')
  })

  it('keeps a word that only looks like a hash', () => {
    assert.strictEqual(plainText('fixed deadbeef cafe'), 'Fixed deadbeef cafe')
  })
})

describe('free text is made plain for a card', () => {
  it('turns a pull request’s address into its number and drops the repository, branch and commit', () => {
    assert.strictEqual(
      plainText(`Waiting for ${URL}: merge_queue AltharIDE/althar main, checks 9b50d2c41e0f`),
      'Waiting for #773: merge queue, checks',
    )
  })

  it('drops an address with no short form, and keeps a file’s path', () => {
    assert.strictEqual(plainText('See https://example.com/docs for the steps'), 'See for the steps')
    assert.strictEqual(plainText('fixing src/board.ts tests'), 'Fixing src/board.ts tests')
  })

  it('keeps to one line, cut between words', () => {
    const long = 'Waiting for the review of the pull request that changes how the board draws its cards'
    const cut = plainText(long)
    assert.isAtMost(cut.length, LINE_MOST + 1)
    assert.isTrue(cut.endsWith('…'))
    assert.isTrue(long.startsWith(cut.slice(0, -1)), 'cut at a word’s end')
    assert.match(long.slice(cut.length - 1), /^ /)
    assert.strictEqual(oneLine('short\nline'), 'short line')
  })

  it('says nothing where nothing plain is left', () => {
    assert.strictEqual(plainText('https://example.com/x'), '')
  })
})
