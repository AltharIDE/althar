import { words } from '@althar/words'
import type { TaskRepositoryHere } from '@althar/contracts'

/*
 * Merging a task's repositories that have no pull request into their default
 * branches on this Mac: what the button says, and what it sends.
 */

/**
 * The button's words: the branch it merges into, or each one's where they
 * differ. Beside a pull request, which merges the rest, it names the
 * repositories it merges.
 */
export const mergeHereLabel = (here: ReadonlyArray<TaskRepositoryHere>, beside = false) => {
  const branches = [...new Set(here.map((repository) => repository.branch))]
  const named = beside ? here.map((repository) => repository.name) : []
  return branches.length === 1 ? words.app.shared.mergeHere.into(named, branches[0] ?? 'main') : words.app.shared.mergeHere.intoEach(named)
}

/** The heads it merges, as last read: none where a repository's branch couldn't be read, which then can't be merged. */
export const headsOf = (here: ReadonlyArray<TaskRepositoryHere>) =>
  here.flatMap((repository) => (repository.head === null ? [] : [{ repository: repository.repository, head: repository.head }]))

/** Where a task's merged branches are as the person sees them, for a push of them to send only that: none where its workspace doesn't say. */
export const tipsOf = (merged: ReadonlyArray<{ readonly repository: string; readonly tip?: string | undefined }>) => {
  const heads = merged.flatMap(({ repository, tip }) => (tip === undefined ? [] : [{ repository, head: tip }]))
  return heads.length === 0 ? {} : { heads }
}
