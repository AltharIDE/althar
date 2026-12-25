import { useLayoutEffect, useRef, useState } from 'react'
import { ThreadDivider } from '@althar/ui/thread'
import { words } from '@althar/words'
import { messageOf } from '../../data/client'
import s from './EarlierTurns.module.css'

/** An item in view, how far down the page it was, and where its box was scrolled to then. */
interface Place {
  readonly element: HTMLElement
  readonly top: number
  readonly box: HTMLElement
  at: number
}

/**
 * Puts the item back where it was in view, as what came above it moved it. Not where the view has moved since: the reader
 * scrolled, or the thread went down to its end as an answer's first words filled more than the window in one frame.
 */
const restore = (place: Place | null) => {
  if (!place?.element.isConnected || Math.abs(place.box.scrollTop - place.at) >= 1) return
  place.box.scrollTop += place.element.getBoundingClientRect().top - place.top
  // Moved here, not by the reader: what came may still be taking its height, which moves it again before this is heard.
  place.at = place.box.scrollTop
}

/** Fetch near the top; preserve a visible item rather than the total height,
 * which can also grow below the reader while an answer streams. */
export function useEarlierTurns(load: (quiet?: boolean) => Promise<void>, version: unknown, earlier: boolean) {
  const sentinel = useRef<HTMLDivElement>(null)
  const anchor = useRef<Place | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  const active = useRef(false)
  const current = useRef(load)
  useLayoutEffect(() => {
    current.current = load
  }, [load])
  const request = async () => {
    if (active.current) return
    active.current = true
    setFailed(null)
    try {
      await current.current(true)
    } catch (error) {
      setFailed(messageOf(error))
    } finally {
      active.current = false
    }
  }
  useLayoutEffect(() => {
    restore(anchor.current)
  }, [version])
  useLayoutEffect(() => {
    const marker = sentinel.current
    if (!marker) return
    let box = marker.parentElement
    while (box && !/(auto|scroll)/.test(getComputedStyle(box).overflowY)) box = box.parentElement
    if (!box) return
    const scroller = box
    const remember = () => {
      // Let the existing bottom follower own streaming while the reader is there.
      if (scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight <= 90) {
        anchor.current = null
        return
      }
      const top = scroller.getBoundingClientRect().top
      const element = Array.from(marker.parentElement!.querySelectorAll<HTMLElement>('[data-item]')).find(
        (item) => item.getBoundingClientRect().bottom > top,
      )
      anchor.current = element ? { element, top: element.getBoundingClientRect().top, box: scroller, at: scroller.scrollTop } : null
    }
    const near = () => scroller.getBoundingClientRect().top - marker.parentElement!.getBoundingClientRect().top < scroller.clientHeight
    // Checks of its own, not the reader's scroll, load only while the thread is too short to scroll back through:
    // otherwise a check on opening, before the thread settles at its latest turn, would read it as at the top.
    const short = () => scroller.scrollHeight - scroller.clientHeight < scroller.clientHeight
    const check = (scrolled: boolean) => {
      if (!near()) {
        anchor.current = null
        return
      }
      remember()
      if ((scrolled || short()) && earlier && !failed && scroller.clientHeight > 0) void request()
    }
    const resize =
      typeof ResizeObserver === 'undefined'
        ? null
        : new ResizeObserver(() => {
            restore(anchor.current)
            // A taller window or collapsed content can bring the top back into reach without a scroll.
            check(false)
          })
    if (marker.parentElement) resize?.observe(marker.parentElement)
    resize?.observe(scroller)
    const onScroll = () => check(true)
    scroller.addEventListener('scroll', onScroll, { passive: true })
    // Recheck after every committed page too: short pages may leave no scrollbar to move.
    const initial = requestAnimationFrame(() => {
      initialFrame = requestAnimationFrame(() => check(false))
    })
    let initialFrame = 0
    return () => {
      scroller.removeEventListener('scroll', onScroll)
      resize?.disconnect()
      cancelAnimationFrame(initial)
      cancelAnimationFrame(initialFrame)
    }
  }, [failed, earlier, version])

  // oxlint-disable-next-line althar/press-at-once -- A read, not a press: earlier turns show as they come (request).
  return { sentinel, failed, request }
}

export function EarlierTurns({
  load,
  version,
  loading,
  earlier,
}: {
  load: (quiet?: boolean) => Promise<void>
  version: unknown
  loading: boolean
  earlier: boolean
}) {
  const { sentinel, failed, request } = useEarlierTurns(load, version, earlier)
  return (
    <div ref={sentinel} className={s.sentinel}>
      {failed ? (
        <ThreadDivider icon="up" action={words.app.conversation.earlierTurns.retry} onAction={() => void request()}>
          {failed}
        </ThreadDivider>
      ) : loading ? (
        <ThreadDivider icon="up">{words.app.conversation.earlierTurns.loading}</ThreadDivider>
      ) : null}
    </div>
  )
}
