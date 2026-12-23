/*
 * The words for the vocabularies that more than one component offers as a
 * choice: the project's rules, the plan's last step, a review's reach; and
 * for those more than one shows: where a task stands, and the board's lanes.
 * One table each, so a setting reads the same wherever it is changed, and a
 * task the same on every card. From the locale files (@althar/words), like
 * every component's `text`; a consumer passes its own.
 */
import { words } from '@althar/words'

import { device } from './device'
import type {
  BlockerStands,
  BoardLane,
  FindingsReach,
  LimitPolicy,
  PermissionPolicy,
  RepositoryRole,
  TaskEnd,
  TaskStatus,
} from './vocabulary'

export interface ChoiceWords {
  title: string
  /** What choosing it means, in a line. */
  note: string
}

const t = words.kit.foundations

export const permissionPolicyText: Record<PermissionPolicy, ChoiceWords> = t.permissionPolicy

export const findingsReachText: Record<FindingsReach, ChoiceWords & { short: string }> = t.findingsReach

export const taskEndText: Record<TaskEnd, ChoiceWords & { short: string }> = { ...t.taskEnd, here: t.taskKeptHere(device.this) }

export const limitPolicyText: Record<LimitPolicy, ChoiceWords> = t.limitPolicy

/** A repository's role, as a choice names it. */
export const repositoryRoleText: Record<RepositoryRole, string> = t.repositoryRole

/** How a task another waits for stands, in a word or two, as a row's end says it: In review. */
export const blockerStandsText: Record<BlockerStands, string> = t.blockerStands

/**
 * Where a task stands, in a word, as its card says it (docs/glossary.md): Needs you, never Waiting on you, which names a
 * stuck lead's call alone. Every card reads it here, the board's, the coordinator's thread's and the kit's, and lint
 * keeps it so (lint/words.js); one that says a status differently spreads it, and names the word it says instead.
 */
export const taskStatusText: Record<TaskStatus, string> = t.taskStatus

/**
 * Stopped, on the kit's own cards, says whose stop it was, as `TaskStatus.Stopped` is yours; the app's say Stopped, and
 * who stopped it under the title.
 */
export const stoppedByYou: string = t.stoppedByYou

/** The board's lanes by name. Running and Needs you are the words of the tasks in them. */
export const boardLaneText: Record<BoardLane, string> = t.boardLane
