import { useCallback, useRef } from 'react'

/*
 * One way to show a press at once (docs/decisions/foundations.md, The UI is instant).
 * What a press changes shows in the frame it is pressed, its call goes behind
 * it, and what fails is taken back, with a line. Presses are numbered in the
 * order they were made. Where they all change one thing, as a setting's do,
 * only the latest is taken back: an older one failing after a later one was
 * made says nothing of what the person wants now.
 */

/** A press: what it shows, its call, and what it does with the answer. Each is given its place among the presses. */
export interface Press<A> {
  /** Changes what shows, before the call goes: the cache, or what is held beside it. */
  readonly show: (at: number) => void
  readonly send: () => Promise<A>
  /** Once the runtime, or the main process, has kept it. */
  readonly kept?: ((answer: A, at: number) => void) | undefined
  /** Where it failed, and still counts: takes back what it showed, as the runtime has it, and says so. */
  readonly back: (failure: unknown, at: number) => void
}

/** The order a screen's presses are made in, where several of these make them: the next press's place in it. */
export type PressOrder = () => number

/**
 * Presses, each shown at once and sent behind it; `press` answers whether it
 * was kept. Of presses that change one thing (`latest`), a failure is taken
 * back only where no press was made after it; otherwise each is. A `send`
 * that throws as it is called, which only a test's fake does, is taken back
 * as one that fails. Where one screen makes its presses through several of
 * these, as a task's own and its conversation's, they share one `order`:
 * what each shows is held by its place, so no two share one, and one made
 * later is later whichever made it.
 */
export const usePress = ({ latest = false, order }: { readonly latest?: boolean; readonly order?: PressOrder } = {}) => {
  const made = useRef(0)
  return useCallback(
    async <A>({ show, send, kept, back }: Press<A>): Promise<boolean> => {
      const at = order === undefined ? made.current + 1 : order()
      made.current = at
      show(at)
      let answer: A
      try {
        answer = await send()
      } catch (failure) {
        if (!latest || at === made.current) back(failure, at)
        return false
      }
      kept?.(answer, at)
      return true
    },
    [latest, order],
  )
}
