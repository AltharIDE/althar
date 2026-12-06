import type { QueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'

import type { ProjectList } from '@althar/contracts'

import { keptStoreOf } from '../features/tabs/kept'
import type { Client } from './client'
import { keys, readAhead, reads, threadReads } from './reads'
import { useServices } from './Services'

/*
 * A task read ahead as the person reaches for it: whatever opens a task says
 * which (`opens`), and as the pointer rests on it, presses it, or the keys'
 * focus comes to it, its thread is read while the click is still on its
 * way, so the task opens on what the window holds. One the window holds and
 * the feed hasn't said is out of date isn't read again, and a press joins a
 * read already under way. A pointer passing over a board on its way
 * elsewhere reads nothing: only one that stays a moment (`REST`). Once read,
 * if the pointer or the keys are still on it, its screen is drawn ahead,
 * hidden (`KeptStore.prepare`), so the click shows it as a kept one shows
 * again; a press is followed by its click too soon for that.
 *
 * Only a task's thread: a project's own conversation opens as its project (the
 * task route's `beforeLoad`), which a thread the window holds as a task's
 * would skip; and with no projects held, which it is can't be told.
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

/** Whether a thread is a task's, as the projects the window holds say. */
const aTask = (cache: QueryClient, threadId: string) => {
  const listed = cache.getQueryData<ProjectList>(keys.projects)
  return listed !== undefined && !listed.projects.some((one) => one.coordinatorThreadId === threadId)
}

/** Reads a task's thread ahead, and once it is read, draws its screen ahead if the person `still` reaches for it. */
const readTask = (client: Client, cache: QueryClient, threadId: string, still?: () => boolean) => {
  if (!aTask(cache, threadId)) return
  const reading = threadReads(reads(client), threadId)
  readAhead(cache, reading)
  if (still === undefined) return
  void Promise.all(reading.map((options) => cache.ensureQueryData(options))).then(
    () => {
      if (still()) keptStoreOf(client).prepare({ kind: 'thread', threadId })
    },
    // Not read: it opens as it would have, reading it then.
    () => undefined,
  )
}

/** Reads ahead, for the whole window, the task whatever the person reaches for opens. */
export const useReadOnIntent = () => {
  const { client, cache } = useServices()
  useEffect(() => {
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
          if (found !== null) timer = setTimeout(() => readTask(client, cache, found.threadId, () => on === found.element), REST)
        },
        // Read at once, and not again as it goes on resting there.
        now: (found: { element: Element; threadId: string }) => {
          clearTimeout(timer)
          on = found.element
          readTask(client, cache, found.threadId)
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

/** Reads ahead the task `threadId` once it has stayed chosen a moment, as a row chosen by the keys in a list whose field keeps the focus, and draws its screen ahead while it stays chosen. */
export const useReadChosen = (threadId: string | undefined) => {
  const { client, cache } = useServices()
  useEffect(() => {
    if (threadId === undefined || threadId === '') return
    let chosen = true
    const timer = setTimeout(() => readTask(client, cache, threadId, () => chosen), REST)
    return () => {
      chosen = false
      clearTimeout(timer)
    }
  }, [client, cache, threadId])
}
