/*
 * The words for the vocabularies that more than one component offers as a
 * choice: the project's rules, the plan's last step, a review's reach; and
 * for those more than one shows: where a task stands, and the board's lanes.
 * One table each, so a setting reads the same wherever it is changed, and a
 * task the same on every card. English defaults, like every component's
 * `text`; a consumer passes its own.
 */
import { device } from './device'
import { BlockerStands, BoardLane, FindingsReach, LimitPolicy, PermissionPolicy, RepositoryRole, TaskEnd, TaskStatus } from './vocabulary'

export interface ChoiceWords {
  title: string
  /** What choosing it means, in a line. */
  note: string
}

export const permissionPolicyText: Record<PermissionPolicy, ChoiceWords> = {
  [PermissionPolicy.Rules]: {
    title: 'Allow, except what you keep',
    note: '“Always ask me” waits for you; “Never” is refused.',
  },
  [PermissionPolicy.Coordinator]: {
    title: 'The coordinator decides',
    note: 'What it can’t decide waits for you.',
  },
  [PermissionPolicy.AllowAll]: { title: 'Allow everything', note: 'Nothing asks.' },
  [PermissionPolicy.Ask]: { title: 'Ask me', note: 'Anything no rule covers waits for you.' },
}

export const findingsReachText: Record<FindingsReach, ChoiceWords & { short: string }> = {
  [FindingsReach.Stuck]: {
    title: 'Only when the lead can’t settle one',
    note: 'The lead fixes or sets aside the rest, and says why',
    short: 'only when the lead can’t settle one',
  },
  [FindingsReach.All]: {
    title: 'Every finding, before the lead acts',
    note: 'The lead waits for your pass over the list',
    short: 'every finding, before the lead acts',
  },
  [FindingsReach.Learn]: {
    title: 'Every finding at first, then fewer',
    note: 'Asks less as you agree with the lead’s calls',
    short: 'every finding at first, then fewer',
  },
}

export const taskEndText: Record<TaskEnd, ChoiceWords & { short: string }> = {
  [TaskEnd.DraftPr]: { title: 'Open a draft PR', note: 'CI runs on it; you mark it ready', short: 'Draft PR' },
  [TaskEnd.ReadyPr]: { title: 'Open a PR for review', note: 'Requests the usual reviewers', short: 'PR for review' },
  [TaskEnd.PushOnly]: { title: 'Push the branch only', note: 'No PR; you open it when you want one', short: 'Push branch' },
  [TaskEnd.KeepHere]: {
    title: `Keep it on ${device.this}`,
    note: 'Nothing pushed; you push it when you want',
    short: `On ${device.this}`,
  },
}

export const limitPolicyText: Record<LimitPolicy, ChoiceWords> = {
  [LimitPolicy.Move]: {
    title: 'Move to the strongest model with usage left',
    note: 'Keeps the step until it ends',
  },
  [LimitPolicy.Wait]: { title: 'Wait for the reset', note: 'Resumes on its own' },
  [LimitPolicy.Ask]: { title: 'Ask me', note: 'With the models that have usage left' },
}

/** A repository's role, as a choice names it. */
export const repositoryRoleText: Record<RepositoryRole, string> = {
  [RepositoryRole.Service]: 'Service',
  [RepositoryRole.Frontend]: 'Frontend',
  [RepositoryRole.Infrastructure]: 'Infrastructure',
  [RepositoryRole.Library]: 'Library',
  [RepositoryRole.Docs]: 'Docs',
  [RepositoryRole.Other]: 'Other',
}

/** How a task another waits for stands, in a word or two, as a row's end says it: In review. */
export const blockerStandsText: Record<BlockerStands, string> = {
  [BlockerStands.Planned]: 'Not started',
  [BlockerStands.Working]: 'Working',
  [BlockerStands.Stuck]: 'Stuck',
  [BlockerStands.Review]: 'In review',
  [BlockerStands.Merged]: 'Merged',
  [BlockerStands.Abandoned]: 'Abandoned',
}

/**
 * Where a task stands, in a word, as its card says it (docs/glossary.md): Needs you, never Waiting on you, which names a
 * stuck lead's call alone. Every card reads it here, the board's, the coordinator's thread's and the kit's, and lint
 * keeps it so (lint/words.js); one that says a status differently spreads it, and names the word it says instead.
 */
export const taskStatusText: Record<TaskStatus, string> = {
  [TaskStatus.Running]: 'Running',
  [TaskStatus.Yours]: 'Needs you',
  [TaskStatus.Done]: 'Done',
  [TaskStatus.Paused]: 'Paused',
  [TaskStatus.Queued]: 'Waiting',
  [TaskStatus.Stopped]: 'Stopped',
}

/**
 * Stopped, on the kit's own cards, says whose stop it was, as `TaskStatus.Stopped` is yours; the app's say Stopped, and
 * who stopped it under the title.
 */
export const stoppedByYou = `${taskStatusText[TaskStatus.Stopped]} by you`

/** The board's lanes by name. Running and Needs you are the words of the tasks in them. */
export const boardLaneText: Record<BoardLane, string> = {
  [BoardLane.Next]: 'Up next',
  [BoardLane.Running]: taskStatusText[TaskStatus.Running],
  [BoardLane.Yours]: taskStatusText[TaskStatus.Yours],
  [BoardLane.Settled]: 'Settled',
}
