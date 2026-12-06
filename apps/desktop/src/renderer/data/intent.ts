import { useEffect } from 'react'

import { readAhead, reads, threadReads } from './reads'
import { useServices } from './Services'

/*
 * A task read ahead as the person reaches for it: whatever opens a task says
 * which (`opens`), and as the pointer rests on it, presses it, or the keys'
 * focus comes to it, its thread is read while the click is still on its
 * way, so the task opens on what the window holds. One the window holds and
 * the feed hasn't said is out of date isn't read again, and a press joins a
 * read already under way. A pointer passing over a board on its way
 * elsewhere reads nothing: only one that stays a moment (`REST`).
 */

/** The attribute that says which task's thread an element opens. */
const OPENS = 'data-opens'

/** How long the pointer or focus stays on what opens a task before it is read: about what it takes to cross a card on the way past. */
export const REST = 80

/** Says that an element opens the task of `threadId`: spread on the card, row or button that opens it. */
export const opens = (threadId: string): { readonly [OPENS]: string } => ({ [OPENS]: threadId })

/** The task `target` opens, from it or whatever holds it, if it opens one. */
const openedBy = (target: EventTarget | null): { element: Element; threadId: string } | null => {
  const element = target instanceof Element ? target.closest(`[${OPENS}]`) : null
  const threadId = element?.getAttribute(OPENS) ?? ''
  return element === null || threadId === '' ? null : { element, threadId }
}

/** Reads ahead, for the whole window, the task whatever the person reaches for opens. */
export const useReadOnIntent = () => {
  const { client, cache } = useServices()
  useEffect(() => {
    const read = reads(client)
    const ahead = (threadId: string) => readAhead(cache, threadReads(read, threadId))
    /** What the pointer, or the focus, rests on, and the read waiting for it to stay: each its own, so one moving on leaves the other's. */
    const resting = () => {
      let on: Element | null = null
      let timer: ReturnType<typeof setTimeout> | undefined
      return {
        settle: (target: EventTarget | null) => {
          const found = openedBy(target)
          if (found?.element === on) return
          clearTimeout(timer)
          on = found?.element ?? null
          if (found !== null) timer = setTimeout(() => ahead(found.threadId), REST)
        },
        // Read at once, and not again as it goes on resting there.
        now: (found: { element: Element; threadId: string }) => {
          clearTimeout(timer)
          on = found.element
          ahead(found.threadId)
        },
        stop: () => clearTimeout(timer),
      }
    }
    const pointer = resting()
    const focus = resting()
    const onOver = (event: PointerEvent) => pointer.settle(event.target)
    // Out of the window altogether: nothing is pointed at.
    const onOut = (event: PointerEvent) => {
      if (event.relatedTarget === null) pointer.settle(null)
    }
    // A press can't wait: the click follows it.
    const onDown = (event: PointerEvent) => {
      const found = openedBy(event.target)
      if (found !== null) pointer.now(found)
    }
    const onFocus = (event: FocusEvent) => focus.settle(event.target)
    document.addEventListener('pointerover', onOver, { passive: true })
    document.addEventListener('pointerout', onOut, { passive: true })
    document.addEventListener('pointerdown', onDown, { capture: true, passive: true })
    document.addEventListener('focusin', onFocus)
    return () => {
      pointer.stop()
      focus.stop()
      document.removeEventListener('pointerover', onOver)
      document.removeEventListener('pointerout', onOut)
      document.removeEventListener('pointerdown', onDown, { capture: true })
      document.removeEventListener('focusin', onFocus)
    }
  }, [client, cache])
}

/** Reads ahead the task `threadId` once it has stayed chosen a moment, as a row chosen by the keys in a list whose field keeps the focus. */
export const useReadChosen = (threadId: string | undefined) => {
  const { client, cache } = useServices()
  useEffect(() => {
    if (threadId === undefined || threadId === '') return
    const timer = setTimeout(() => readAhead(cache, threadReads(reads(client), threadId)), REST)
    return () => clearTimeout(timer)
  }, [client, cache, threadId])
}
