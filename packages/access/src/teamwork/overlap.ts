import { call } from '../rules/rules'

/**
 * Which other tasks a piece of work runs into, before it becomes a merge conflict. A plan names the repositories and
 * paths it expects to touch; a running task has the files it changed. Two outlines overlap where they share a file, a
 * folder one of them names, or a folder near the top of a repository; knowing only the repository is the weakest kind.
 * The rules are the Rust's (core/src/overlap.rs).
 */

export interface Touch {
  /** The project's repository binding. */
  readonly repository: string
  /** Files changed, or files and folders a plan names (a folder ends in `/`). Empty: somewhere in the repository. */
  readonly paths: ReadonlyArray<string>
}

export interface Outline {
  readonly task: string
  readonly owner: string
  readonly touches: ReadonlyArray<Touch>
}

export type Strength = 'same_files' | 'same_folder' | 'same_repository'

export interface Overlap {
  readonly task: string
  readonly owner: string
  readonly repository: string
  readonly strength: Strength
  /** The paths, from both sides, that meet. */
  readonly paths: ReadonlyArray<string>
}

/**
 * The overlaps of one outline with others, strongest first, one per task and repository. Two tasks in the same
 * repository that touch far apart folders don't overlap; two that only say the repository do, weakly. Ties go by task,
 * in code-unit order, the same on every computer.
 */
export const overlaps = (
  mine: Outline,
  others: ReadonlyArray<Outline>,
  options: { readonly folderDepth?: number } = {},
): ReadonlyArray<Overlap> => call<ReadonlyArray<Overlap>>('overlaps', { mine, others, folderDepth: options.folderDepth })
