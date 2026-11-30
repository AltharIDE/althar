import { describe, expect, it } from 'vitest'

import { type IssueChange, issueChangesText } from '../src/coordinator/IssueChanges/IssueChanges'
import { type LaunchStep, taskLaunchText } from '../src/coordinator/TaskLaunch/TaskLaunch'
import { changeViewText, worstFirst } from '../src/outputs/ChangeView/ChangeView'
import { TaskEnd } from '../src/foundations/vocabulary'

/*
 * What a plan, an issue-change card and a change's view say in the states
 * their stories don't reach: each ending, each field, and each count at one
 * and at several.
 */

const step = (label: string, agents: number): LaunchStep =>
  ({ label, agents: Array.from({ length: agents }, () => ({})) }) as unknown as LaunchStep

describe('a plan’s words', () => {
  it('names who does each step: the lead, a reviewer beside it, or the step alone', () => {
    expect(taskLaunchText.owner(0, step('Implement', 1), 0)).toBe('Lead for this task')
    expect(taskLaunchText.owner(1, step('Implement', 2), 1)).toBe('Reviewer 2 · Implement')
    expect(taskLaunchText.owner(1, step('Implement', 1), 0)).toBe('Implement')
  })

  it('says when it starts, in seconds while short and in minutes after', () => {
    expect(taskLaunchText.startsIn(30)).toBe('Starts in 30s')
    expect(taskLaunchText.startsIn(120)).toBe('Starts in 2 min')
    expect(taskLaunchText.startsAfterSeen(45)).toBe('Starts 45s after you’ve seen it')
    expect(taskLaunchText.startsAfterSeen(180)).toBe('Starts 3 min after you’ve seen it')
    expect(taskLaunchText.announce(30)).toBe('Starts in 30 seconds')
    expect(taskLaunchText.announce(120)).toBe('Starts in 2 minutes')
  })

  it('says a push-only plan works toward its branch and any other goes into it', () => {
    expect(taskLaunchText.into(TaskEnd.PushOnly)).toBe('toward')
    expect(taskLaunchText.into(TaskEnd.DraftPr)).toBe('into')
    expect(taskLaunchText.into(TaskEnd.ReadyPr)).toBe('into')
  })

  it('counts the tasks it waits for, one, two or more', () => {
    expect(taskLaunchText.startsWhen(1)).toBe('Starts when it merges')
    expect(taskLaunchText.startsWhen(2)).toBe('Starts when both merge')
    expect(taskLaunchText.startsWhen(4)).toBe('Starts when all 4 merge')
    expect(taskLaunchText.skipStep(step('Review', 1))).toBe('Skip the review')
  })
})

describe('an issue-change card’s words', () => {
  it('names each field and what it becomes, including taking one away', () => {
    const parts = (change: IssueChange) => issueChangesText.parts(change)
    expect(parts({ field: 'status', to: 'Done' })).toEqual(['Status', 'Done'])
    expect(parts({ field: 'status', to: null })).toEqual(['Status', 'none'])
    expect(parts({ field: 'close', to: null })).toEqual(['Close', null])
    expect(parts({ field: 'priority', to: null })).toEqual(['Priority', 'none'])
    expect(parts({ field: 'assignee', to: null })).toEqual(['Unassign', null])
    expect(parts({ field: 'assignee', to: 'ann' })).toEqual(['Assignee', 'ann'])
    expect(parts({ field: 'project', to: null })).toEqual(['Out of its project', null])
    expect(parts({ field: 'project', to: 'Site' })).toEqual(['Project', 'Site'])
    expect(parts({ field: 'milestone', to: null })).toEqual(['Out of its milestone', null])
    expect(parts({ field: 'cycle', to: null })).toEqual(['Out of its cycle', null])
    expect(parts({ field: 'parent', to: null })).toEqual(['Out of its parent', null])
    expect(parts({ field: 'parent', to: 'DEV-1' })).toEqual(['Part of', 'DEV-1'])
    expect(parts({ field: 'estimate', to: null })).toEqual(['Estimate', 'none'])
    expect(parts({ field: 'type', to: null })).toEqual(['Type', 'none'])
    expect(parts({ field: 'components', to: null })).toEqual(['Components', 'none'])
    expect(parts({ field: 'components', to: '' })).toEqual(['Components', 'none'])
    expect(parts({ field: 'components', to: 'api' })).toEqual(['Components', 'api'])
    expect(parts({ field: 'due', to: null })).toEqual(['No due date', null])
    expect(parts({ field: 'due', to: '2025-12-01' })).toEqual(['Due', '2025-12-01'])
    expect(parts({ field: 'title', to: null })).toEqual(['Title', '“”'])
    expect(parts({ field: 'description', to: null })).toEqual(['New description', null])
    expect(parts({ field: 'comment', to: 'Hello' })).toEqual(['Comment', null])
    expect(parts({ field: 'link', to: 'https://example.test' })).toEqual(['Link the pull request', null])
    expect(parts({ field: 'labels', add: ['perf'], remove: ['bug'] })).toEqual(['Labels', '+perf −bug'])
    expect(parts({ field: 'assignees', add: ['ann'], remove: [] })).toEqual(['Assignees', '+ann'])
  })

  it('moves a status or a close from where it stood, and writes each other field in its own shape', () => {
    const change = (one: IssueChange, from?: string | null, became?: string | null) => issueChangesText.change(one, from, became)
    expect(change({ field: 'status', to: 'Done' }, 'In Progress')).toBe('In Progress → Done')
    expect(change({ field: 'status', to: null }, 'In Progress')).toBe('In Progress → none')
    expect(change({ field: 'close', to: null }, 'In Progress')).toBe('In Progress → Done')
    expect(change({ field: 'close', to: null }, 'In Progress', 'Closed')).toBe('In Progress → Closed')
    expect(change({ field: 'close', to: null })).toBe('Close')
    expect(change({ field: 'status', to: 'Done' })).toBe('Status → Done')
    expect(change({ field: 'labels', add: ['perf'], remove: ['bug'] })).toBe('Labels +perf −bug')
    expect(change({ field: 'assignees', add: [], remove: ['ann'] })).toBe('Assignees −ann')
    expect(change({ field: 'title', to: 'New' })).toBe('Title → “New”')
    expect(change({ field: 'assignee', to: null })).toBe('Unassign')
    expect(issueChangesText.kicker([])).toBe('Issue changes')
    expect(issueChangesText.kicker(['Linear', 'GitHub'])).toBe('Issue changes · Linear, GitHub')
  })
})

describe('a change view’s words', () => {
  it('counts files, findings, comments and their sums at one and at several', () => {
    expect(changeViewText.files(1)).toBe('1 file')
    expect(changeViewText.files(3)).toBe('3 files')
    expect(changeViewText.findingCount(1)).toBe('1 finding')
    expect(changeViewText.findingCount(2)).toBe('2 findings')
    expect(changeViewText.send(1)).toBe('Send 1 comment')
    expect(changeViewText.send(2)).toBe('Send 2 comments')
    expect(changeViewText.commentCount(1)).toBe('1 comment')
    expect(changeViewText.commentCount(4)).toBe('4 comments')
    expect(changeViewText.generated(2, 1)).toBe('Made by a tool, not written: 2 lines added, 1 removed. Its diff is folded.')
    expect(changeViewText.findingsSum(1, 0, 0)).toBe('1 open')
    expect(changeViewText.findingsSum(0, 2, 0)).toBe('2 fixed')
    expect(changeViewText.findingsSum(0, 0, 3)).toBe('3 kept')
    expect(changeViewText.findingsSum(1, 2, 3)).toBe('1 open, 2 fixed, 3 kept')
    expect(changeViewText.findingsSum(0, 0, 0)).toBe('')
  })

  it('puts the worst findings first, keeping the reviewer’s order within a weight', () => {
    const findings = [
      { id: 'nit', weight: 'nit' as const },
      { id: 'blocking', weight: 'blocking' as const },
      { id: 'minor', weight: 'minor' as const },
      { id: 'major', weight: 'major' as const },
      { id: 'blocking-2', weight: 'blocking' as const },
    ]
    expect(worstFirst(findings).map((one) => one.id)).toEqual(['blocking', 'blocking-2', 'major', 'minor', 'nit'])
  })
})
