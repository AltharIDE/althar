/* Merging from the window (shared/merges). */

/** The button that merges a task’s work into the branches here (shared/merges/mergeHere.ts). */
const mergeHere = {
  /** Into one branch, naming the repositories where it is said beside them. */
  into: (repositories: ReadonlyArray<string>, branch: string) =>
    repositories.length === 0 ? `Merge into ${branch}` : `Merge ${repositories.join(' and ')} into ${branch}`,
  /** Where each repository has a default branch of its own. */
  intoEach: (repositories: ReadonlyArray<string>) =>
    repositories.length === 0 ? 'Merge into each default branch' : `Merge ${repositories.join(' and ')} into each default branch`,
}

export const merges = { mergeHere }
