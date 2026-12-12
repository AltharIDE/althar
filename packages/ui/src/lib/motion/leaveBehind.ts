import { useLayoutEffect, useRef, useState } from 'react'

import { MOTION, reducedMotion, type Timing } from './motion'

export interface LeaveBehindOptions {
  timing?: Timing
  /** Asked once it has gone: true where nothing should be left, as when something took its place. */
  unless?: () => boolean
}

/*
 * What goes as its consumer takes it away, as a dialog does when it is
 * unmounted: a still copy of it, left where it was for as long as it takes to
 * go, then nothing. What was live goes at once; the copy is inert, hidden from
 * assistive technology, lets the pointer through, and sits under anything live
 * at its level, so nothing waits on it and nothing it shows can be mistaken
 * for what answers. It goes from what the element showed as it went, so one
 * taken away while it was still arriving turns back from there rather than
 * jumping to whole first. Called as the element unmounts; where it is still on
 * the page a moment later, it wasn't going (React's strict mode trying an
 * effect again), and nothing is left behind. What it gives back takes the copy
 * away at once.
 */
export function leaveBehind(element: HTMLElement | null, frames: Keyframe[], options: LeaveBehindOptions = {}): () => void {
  const { timing = MOTION.exit, unless } = options
  let retired = false
  let copy: HTMLElement | undefined
  const retire = () => {
    retired = true
    copy?.remove()
  }
  if (element === null || typeof element.animate !== 'function') return retire
  const start = shownFrom(element, frames[0])
  const still = element.cloneNode(true) as HTMLElement
  const scrolled = element.scrollTop
  // A field shows what was typed in it, not what it started with.
  const fields = element.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>('input, textarea, select')
  const copies = still.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>('input, textarea, select')
  fields.forEach((field, i) => {
    const same = copies[i]
    if (same !== undefined) same.value = field.value
  })
  queueMicrotask(() => {
    if (retired || element.isConnected || unless?.() === true) return
    for (const named of [still, ...still.querySelectorAll('[id]')]) named.removeAttribute('id')
    still.removeAttribute('role')
    still.setAttribute('aria-hidden', 'true')
    still.inert = true
    still.style.animation = 'none'
    still.style.pointerEvents = 'none'
    document.body.append(still)
    const level = Number.parseInt(getComputedStyle(still).zIndex, 10)
    if (Number.isFinite(level)) still.style.zIndex = String(level - 1)
    still.scrollTop = scrolled
    copy = still
    const gone = () => still.remove()
    still.animate([start ?? {}, ...frames.slice(1)], { ...timing, fill: 'forwards' }).finished.then(gone, gone)
  })
  return retire
}

/** The first frame, with the opacity and transform the element shows now in place of those written, where it shows them. */
function shownFrom(element: HTMLElement, first: Keyframe | undefined): Keyframe | undefined {
  if (first === undefined || !element.isConnected) return first
  const shown = getComputedStyle(element)
  const from: Keyframe = { ...first }
  if ('opacity' in first && shown.opacity !== '') from.opacity = shown.opacity
  if ('transform' in first && shown.transform !== '' && shown.transform !== 'none') from.transform = shown.transform
  return from
}

/*
 * The modals on the page, by when they opened, and the pictures of those that
 * went still fading. One that opens takes the place of what is fading; one
 * that goes as another opens in its place, as a walk hands one dialog to the
 * next, goes at once. One that goes from over another that stays fades.
 */
let opened = 0
const open = new Set<number>()
const fading = new Set<() => void>()

/**
 * A modal that opens as it mounts and closes as it unmounts, going quicker than
 * it came: its scrim fades, and its box goes by `going` (given whether motion is
 * reduced), from what it showed. Give back `scrim` and `box` as their refs. The
 * portal draws them a render after the modal mounts, and lets go of them as it
 * unmounts, so each is kept as it was last on the page. One mounted while it
 * shows nothing (`shown` false) isn't on the page, and takes no one's place.
 */
export function useModalExit(going: (reduced: boolean) => Keyframe[], shown = true) {
  const [kept] = useState(() => {
    const scrim: { last: HTMLElement | null } = { last: null }
    const box: { last: HTMLElement | null } = { last: null }
    const keep = (into: { last: HTMLElement | null }) => (element: HTMLElement | null) => {
      if (element !== null) into.last = element
    }
    return { scrim, box, refs: { scrim: keep(scrim), box: keep(box) } }
  })
  const frames = useRef(going)
  useLayoutEffect(() => {
    frames.current = going
  })
  useLayoutEffect(() => {
    if (!shown) return
    const mine = ++opened
    open.add(mine)
    for (const retire of fading) retire()
    fading.clear()
    return () => {
      open.delete(mine)
      const replaced = () => [...open].some((other) => other > mine)
      fading.add(leaveBehind(kept.scrim.last, [{ opacity: 1 }, { opacity: 0 }], { unless: replaced }))
      fading.add(leaveBehind(kept.box.last, frames.current(reducedMotion()), { unless: replaced }))
    }
  }, [kept, shown])
  return kept.refs
}
