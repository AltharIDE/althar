import { describe, expect, it } from 'vitest'

import { type MergeNeed, mergeNeedsText } from '../src/outputs/ChangeSet/MergeNeeds'

/*
 * What merging needs says about each thing a host can hold a change by, in
 * each state it can stand in (DEV-204): what the person reads, and what the
 * card tells them to do about it.
 */

const said = (need: MergeNeed) => mergeNeedsText.said(need, 'GitHub', 'main')
const todo = (need: MergeNeed) => mergeNeedsText.todo(need, 'GitHub')

describe('what merging needs says', () => {
  it('says how many of a change’s checks passed, failed or still run, and names them where the host does', () => {
    expect(said({ kind: 'checks', state: 'unknown' })).toBe('No checks have run yet')
    expect(said({ kind: 'checks', state: 'unmet', who: ['build'] })).toBe('build failed')
    expect(said({ kind: 'checks', state: 'unmet', who: ['build', 'lint'], required: ['build', 'lint'] })).toBe(
      '2 required checks failed: build, lint',
    )
    expect(said({ kind: 'checks', state: 'waiting', who: ['build', 'lint'] })).toBe('Waiting on build and lint')
    expect(said({ kind: 'checks', state: 'waiting', have: 1, need: 2, required: ['build', 'lint'] })).toBe(
      '1 of 2 required checks passed',
    )
    expect(said({ kind: 'checks', state: 'met', need: 0, required: [] })).toBe('No checks required')
    expect(said({ kind: 'checks', state: 'met', need: 1 })).toBe('1 check passed')
    expect(said({ kind: 'checks', state: 'met', need: 1, required: ['build'] })).toBe('The required check passed')
    expect(said({ kind: 'checks', state: 'met', need: 2 })).toBe('2 checks passed')
  })

  it('says what approvals a change has and still needs, and who gave them or is asked', () => {
    expect(said({ kind: 'approvals', state: 'met', who: ['ben'] })).toBe('Approved by ben')
    expect(said({ kind: 'approvals', state: 'met' })).toBe('Approved')
    expect(said({ kind: 'approvals', state: 'waiting', who: ['ann', 'ben'] })).toBe('Waiting on a review from ann and ben')
    expect(said({ kind: 'approvals', state: 'unknown', who: ['ben'] })).toBe(
      'Approved by ben; how many it needs, GitHub doesn’t say',
    )
    expect(said({ kind: 'approvals', state: 'unknown' })).toBe('Approvals: GitHub doesn’t say')
    expect(said({ kind: 'approvals', state: 'unmet' })).toBe('Needs an approval')
    expect(said({ kind: 'approvals', state: 'unmet', have: 0, need: 2 })).toBe('Needs 2 approvals')
    expect(said({ kind: 'approvals', state: 'unmet', have: 1, need: 2 })).toBe('Needs 1 more approval')
    expect(said({ kind: 'approvals', state: 'unmet', have: 1, need: 3 })).toBe('Needs 2 more approvals')
  })

  it('says a code owner’s review, a request for changes and unresolved conversations', () => {
    expect(said({ kind: 'code_owners', state: 'met' })).toBe('Code owners’ review in')
    expect(said({ kind: 'code_owners', state: 'waiting', who: ['ann'] })).toBe('Waiting on a code owner: ann')
    expect(said({ kind: 'code_owners', state: 'unmet' })).toBe('Needs a code owner’s review')
    expect(said({ kind: 'code_owners', state: 'unknown' })).toBe('Code owners’ review: GitHub doesn’t say')

    expect(said({ kind: 'changes_requested', state: 'met' })).toBe('No changes requested')
    expect(said({ kind: 'changes_requested', state: 'unknown' })).toBe('Changes requested: GitHub doesn’t say')
    expect(said({ kind: 'changes_requested', state: 'unmet', who: ['ben', 'ann'] })).toBe(
      'Changes requested by ben and ann',
    )
    expect(said({ kind: 'changes_requested', state: 'unmet' })).toBe('Changes requested')

    expect(said({ kind: 'conversations', state: 'met' })).toBe('Conversations resolved')
    expect(said({ kind: 'conversations', state: 'unknown' })).toBe('Conversations resolved: GitHub doesn’t say')
    expect(said({ kind: 'conversations', state: 'unmet' })).toBe('Conversations unresolved')
    expect(said({ kind: 'conversations', state: 'unmet', have: 1, need: 2 })).toBe('1 conversation unresolved')
    expect(said({ kind: 'conversations', state: 'unmet', have: 0, need: 3 })).toBe('3 conversations unresolved')
  })

  it('says how far behind its target a change is, and what the branch would conflict with', () => {
    expect(said({ kind: 'up_to_date', state: 'met' })).toBe('Up to date with main')
    expect(said({ kind: 'up_to_date', state: 'unknown', have: 2 })).toBe(
      '2 commits behind main; whether it must be up to date, GitHub doesn’t say',
    )
    expect(said({ kind: 'up_to_date', state: 'unknown' })).toBe('Up to date with main: GitHub doesn’t say')
    expect(said({ kind: 'up_to_date', state: 'unmet', have: 1 })).toBe('1 commit behind main')
    expect(said({ kind: 'up_to_date', state: 'unmet', have: 4 })).toBe('4 commits behind main')
    expect(said({ kind: 'up_to_date', state: 'unmet' })).toBe('Behind main')

    expect(said({ kind: 'conflicts', state: 'met' })).toBe('No conflicts with main')
    expect(said({ kind: 'conflicts', state: 'unmet' })).toBe('Conflicts with main')
    expect(said({ kind: 'conflicts', state: 'waiting' })).toBe('Conflicts with main: not worked out yet')
  })

  it('says a draft, commits waiting to go up, unsigned commits, a linear history and the merge queue', () => {
    expect(said({ kind: 'draft', state: 'met' })).toBe('Not a draft')
    expect(said({ kind: 'draft', state: 'unmet' })).toBe('A draft')

    expect(said({ kind: 'pushed', state: 'met' })).toBe('Nothing to push')
    expect(said({ kind: 'pushed', state: 'unmet', have: 2, said: '2 commits not shipped' })).toBe('2 commits not shipped')
    expect(said({ kind: 'pushed', state: 'waiting', have: 1 })).toBe('1 commit going up')
    expect(said({ kind: 'pushed', state: 'unmet', have: 2 })).toBe('2 commits not pushed')
    expect(said({ kind: 'pushed', state: 'unmet' })).toBe('Its branch has parted from it')

    expect(said({ kind: 'signatures', state: 'met' })).toBe('Commits signed')
    expect(said({ kind: 'signatures', state: 'unknown' })).toBe('Commits signed: GitHub doesn’t say')
    expect(said({ kind: 'signatures', state: 'unmet', have: 0 })).toBe('A commit not signed')
    expect(said({ kind: 'signatures', state: 'unmet', have: 3 })).toBe('3 commits not signed')

    expect(said({ kind: 'linear_history', state: 'met' })).toBe('Merges as a squash or rebase, for a linear history')
    expect(said({ kind: 'linear_history', state: 'unmet' })).toBe('Needs a linear history: no merge commits')

    expect(said({ kind: 'merge_queue', state: 'waiting' })).toBe('In the merge queue')
    expect(said({ kind: 'merge_queue', state: 'met' })).toBe('Merges through the merge queue')

    expect(said({ kind: 'other', state: 'unmet', said: 'A rule Althar cannot read' })).toBe('A rule Althar cannot read')
    expect(said({ kind: 'other', state: 'unknown' })).toBe('Something else: GitHub doesn’t say')
    expect(said({ kind: 'other', state: 'unmet' })).toBe('GitHub holds it back for a rule Althar can’t read')
  })

  it('says what to do about each thing it can be missing, and nothing for what waits or is met', () => {
    expect(todo({ kind: 'approvals', state: 'unmet' })).toBe('Ask for a review')
    expect(todo({ kind: 'code_owners', state: 'unmet' })).toBe('Ask for a review')
    expect(todo({ kind: 'up_to_date', state: 'unmet' })).toBe('Update the branch')
    expect(todo({ kind: 'draft', state: 'unmet' })).toBe('Mark it ready')
    expect(todo({ kind: 'pushed', state: 'unmet', have: 2 })).toBe('Push them')
    expect(todo({ kind: 'pushed', state: 'unmet', have: 1, said: '1 commit not shipped' })).toBe('Ship them')
    expect(todo({ kind: 'pushed', state: 'unmet' })).toBeNull()
    expect(todo({ kind: 'linear_history', state: 'unmet' })).toBe('See it on GitHub')
    expect(todo({ kind: 'other', state: 'unmet' })).toBe('See it on GitHub')
    expect(todo({ kind: 'checks', state: 'unmet' })).toBe('Ask the lead')
    expect(todo({ kind: 'checks', state: 'waiting' })).toBeNull()

    expect(mergeNeedsText.apart({ passed: 0, failed: ['preview'], running: 0 })).toBe('optional preview failed')
    expect(mergeNeedsText.apart({ passed: 0, failed: ['ui', 'site'], running: 0 })).toBe('2 optional failed')
    expect(mergeNeedsText.apart({ passed: 0, failed: [], running: 2 })).toBe('2 optional running')
    expect(mergeNeedsText.apart({ passed: 2, failed: [], running: 0 })).toBeNull()
    expect(mergeNeedsText.more(1)).toBe('1 more met')
    expect(mergeNeedsText.more(3)).toBe('3 more met')
    expect(mergeNeedsText.all('GitHub')).toBe('Everything GitHub needs is met')
    expect(mergeNeedsText.optional).toBe('Optional')
    expect(mergeNeedsText.state).toEqual({ met: 'Met', unmet: 'Missing', waiting: 'Waiting', unknown: 'Not known' })
  })
})
