import type { CheckoutMidway, CheckoutWait } from '@althar/contracts'

/*
 * How a task working Local is said (ADR-091): in the person's own checkout,
 * one task at a time, rather than in a worktree of its own.
 */

/** A step of git's, as it is said: `git am` by its name, and one a newer workspace names that this window doesn't know, plainly. */
const stepOf = (midway: CheckoutMidway) => (midway === 'unknown' ? 'step of git’s' : midway === 'am' ? 'git am' : midway)

/** The files git doesn't track that it won't switch the checkout over, in a few words: the one, or how many. */
const overWords = (repository: string, files: ReadonlyArray<string>) =>
  files.length === 1 ? `${repository}’s untracked ${files[0]} is` : `${files.length} of ${repository}’s untracked files are`

export const localText = {
  /** Up next, what it waits for, in place of its place in line. */
  after: (wait: CheckoutWait) =>
    wait.why === 'taken'
      ? `After ${wait.by.title}`
      : wait.overwrites !== undefined && wait.overwrites.length > 0
        ? `Once ${overWords(wait.repository, wait.overwrites)} moved or removed`
        : wait.midway !== undefined
          ? `Once ${wait.repository}’s ${stepOf(wait.midway)} is finished`
          : `Once ${wait.repository}’s changes are committed`,
  /** On a card or in the header, what it waits for. */
  waits: (wait: CheckoutWait) =>
    wait.why === 'taken'
      ? `Waits for Local: ${wait.by.title} is there`
      : wait.overwrites !== undefined && wait.overwrites.length > 0
        ? `Waits until ${overWords(wait.repository, wait.overwrites)} moved or removed`
        : wait.midway !== undefined
          ? `Waits until ${wait.repository}’s ${stepOf(wait.midway)} is finished`
          : `Waits until ${wait.repository}’s changes are committed`,
  /** Its word, as a waiting card says it. */
  word: 'Waits for Local',
  /** Where it works, beside the lead's model, and in full on pointing. */
  place: 'Local',
  inCheckout: 'Works in your checkout',
  inCheckoutAt: (path: string) => `Works in your checkout, ${path}`,
}
