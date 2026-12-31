/*
 * Why tasks that conflict weren't asked of their leads, or couldn't be looked at for a conflict, kept while Althar runs: by the
 * task, then by what each reason is about, a pull request's link or a branch merging here (`hereOf`), so what is found of one
 * says nothing of another. A task's card says the first that stands.
 */

interface Unsent {
  readonly why: string
  /** It was looked at, and conflicts. */
  readonly checked: boolean
  /** On its card; else only in the log. */
  readonly shown: boolean
  /** Said of the person's Resolve now: it stays, though the rules leave the conflict to them, until it is answered. */
  readonly pressed: boolean
}

/** What a reason about a repository's branch merging here is kept by. */
export const hereOf = (repository: { readonly slug: string; readonly base: string }) => `${repository.slug}:${repository.base}`

export const makeUnsentConflicts = () => {
  const kept = new Map<string, Map<string, Unsent>>()

  /** What the task's card says: of what conflicts, before what couldn't be looked at. */
  const of = (taskId: string) => {
    const shown = [...(kept.get(taskId)?.values() ?? [])].filter((one) => one.shown)
    return shown.find((one) => one.checked) ?? shown[0]
  }

  /** Changes what is kept of a task: whether its card says something else from it. */
  const changing = (taskId: string, change: (all: Map<string, Unsent>) => void) => {
    const was = of(taskId)
    const all = kept.get(taskId) ?? new Map<string, Unsent>()
    change(all)
    if (all.size === 0) kept.delete(taskId)
    else kept.set(taskId, all)
    const now = of(taskId)
    return was?.why !== now?.why || was?.checked !== now?.checked
  }

  return {
    of,
    isPressed: (taskId: string, about: string) => kept.get(taskId)?.get(about)?.pressed === true,
    /** Kept, in the place of what was said of it before: whether that is new, and whether the card says something else. */
    say: (taskId: string, about: string, unsent: Unsent) => {
      const was = kept.get(taskId)?.get(about)
      const pressed = unsent.pressed || was?.pressed === true
      return { isNew: was?.why !== unsent.why, shows: changing(taskId, (all) => all.set(about, { ...unsent, pressed })) }
    },
    /** Nothing to say of it any more. */
    forget: (taskId: string, about: string) => changing(taskId, (all) => all.delete(about)),
    /** Of what the task has still, and nothing else. */
    only: (taskId: string, still: ReadonlyArray<string>) =>
      changing(taskId, (all) => {
        for (const about of all.keys()) if (!still.includes(about)) all.delete(about)
      }),
    forgetAll: (taskId: string) => void kept.delete(taskId),
  }
}

export type UnsentConflicts = ReturnType<typeof makeUnsentConflicts>
