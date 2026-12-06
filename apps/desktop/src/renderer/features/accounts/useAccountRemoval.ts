import { useCallback, useEffect, useRef, useState } from 'react'

/*
 * Removing an account, with a moment to take it back. It leaves the list in the frame it is pressed, Undo in its place;
 * only once that moment passes, or the screen goes, is it removed in the runtime, since removing signs out and deletes a
 * folder Althar made, which no Undo could bring back. Another removed meanwhile sends the first on at once.
 */

/** How long a removed account waits, Undo in its place, before it goes. */
export const UNDO_FOR = 6000

/** An account being removed: which, whose, its name, and where it stood in its agent's list. */
export interface Removing {
  readonly accountId: string
  readonly agentId: string
  readonly name: string
  readonly at: number
}

export interface AccountRemoval {
  /** The one being removed, until its moment passes or it is taken back. */
  readonly removing: Removing | null
  readonly remove: (removing: Removing) => void
  readonly undo: () => void
}

export const useAccountRemoval = (remove: (accountId: string) => Promise<void>, wait = UNDO_FOR): AccountRemoval => {
  const [removing, setRemoving] = useState<Removing | null>(null)
  const pending = useRef<{ readonly removing: Removing; readonly timer: ReturnType<typeof setTimeout> } | null>(null)
  // The latest way to remove, so one sent as the screen goes uses it.
  const removeNow = useRef(remove)
  removeNow.current = remove
  /** Sends the one waiting on to the runtime, now. */
  const send = useCallback(() => {
    const now = pending.current
    if (now === null) return
    clearTimeout(now.timer)
    pending.current = null
    void removeNow.current(now.removing.accountId).catch(() => undefined)
  }, [])
  // Leaving the screen, the one waiting goes: Undo was there to be pressed while it showed.
  useEffect(() => send, [send])
  return {
    removing,
    remove: useCallback(
      (next: Removing) => {
        send()
        const timer = setTimeout(() => {
          send()
          setRemoving(null)
        }, wait)
        pending.current = { removing: next, timer }
        setRemoving(next)
      },
      [send, wait],
    ),
    undo: useCallback(() => {
      const now = pending.current
      if (now !== null) clearTimeout(now.timer)
      pending.current = null
      setRemoving(null)
    }, []),
  }
}
