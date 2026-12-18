/*
 * The order a task's pull requests stand in on its change card, which a merge of the whole task follows: one rule for the
 * window, which draws the card, and the runtime, which merges them.
 */

/** Which change of its task a pull request is of: the change's own id where the task has several, else its repository's. */
export const changeKeyOf = (one: {
  readonly changeId?: string | null | undefined
  readonly slug: string | null
  readonly repository: string
}): string => one.changeId ?? one.slug ?? one.repository

/**
 * A task's pull requests, given in the order they were opened, by the change each is of. A change stands where its first one
 * opened, so one that replaces a closed or merged one takes its place, rather than going last.
 */
export const byChange = <A>(opened: ReadonlyArray<A>, keyOf: (one: A) => string): ReadonlyArray<ReadonlyArray<A>> => {
  const groups = new Map<string, Array<A>>()
  for (const one of opened) {
    const key = keyOf(one)
    const group = groups.get(key)
    if (group === undefined) groups.set(key, [one])
    else group.push(one)
  }
  return [...groups.values()]
}
