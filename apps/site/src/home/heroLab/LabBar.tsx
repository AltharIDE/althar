import { useEffect, useState } from 'react'

import s from './LabBar.module.css'
import type { ReviewTake } from './sections/Reviewed'
import type { StepsLook } from './sections/Steps'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * where the review's graph might take the page dark (6 to 9), the review's
 * three steps under it (1 to 4), the style its steps are drawn in (J to
 * N), a texture under the page (F to I) and the nav (A to E), by its buttons
 * or those keys. The address keeps them all
 * (`?review=7&steps=2&drawn=l&texture=g&nav=a`), so a reload or a shared
 * link opens on them.
 */

const GROUPS = {
  review: {
    name: 'Review',
    options: [
      { id: '6', name: 'Paper', note: 'The drawn graph on the page’s paper' },
      { id: '7', name: 'Band', note: 'The section a band of the night, edge to edge' },
      { id: '8', name: 'Night', note: 'The whole page goes dark while the section has the window’s middle, then comes back' },
      { id: '9', name: 'Island', note: 'The night as a panel in the paper' },
    ],
  },
  steps: {
    name: 'Steps',
    options: [
      { id: '1', name: 'Words', note: 'As it was: three columns of a name and two lines' },
      { id: '2', name: 'Drawn', note: 'Each step an isometric drawing in print, framed as the features are, a name and a line under it' },
      { id: '3', name: 'In step', note: 'The names on a rail under the graph, each lit while the graph is at it' },
      { id: '4', name: 'Beside', note: 'The drawings stacked down beside the heading, nothing under the graph' },
    ],
  },
  drawn: {
    name: 'Drawn',
    options: [
      { id: 'j', name: 'Print', note: 'Sharp, in the footer’s engraving: ink lines, the near faces hatched' },
      { id: 'k', name: 'Soft', note: 'The print, its corners rounded' },
      { id: 'l', name: 'Tile', note: 'Rounded white tiles, as the app’s cards are, their sides shaded, a soft shadow' },
      { id: 'm', name: 'Clay', note: 'Rounder and thicker, shaded with no lines, the one at work in cobalt' },
      { id: 'n', name: 'Line', note: 'Rounded outlines in the icons’ weight' },
    ],
  },
  texture: {
    name: 'Texture',
    options: [
      { id: 'f', name: 'Plain', note: 'As it is' },
      { id: 'g', name: 'Grain', note: 'The paper’s tooth: a fine grain over the whole page' },
      { id: 'h', name: 'Rules', note: 'The page as a sheet: hairlines down the measure, a ruled cross at each section’s head, its number' },
      { id: 'i', name: 'Hatch', note: 'The footer’s engraving lent to the frames: their tint ruled in fine diagonals' },
    ],
  },
  nav: {
    name: 'Nav',
    options: [
      { id: 'a', name: 'Morph', note: 'A row across the page at the top, gathering into the lens once you read on' },
      {
        id: 'b',
        name: 'Notch',
        note: 'Graphite hanging from the top edge, as the Mac’s notch is, drawn in to the mark and Download as you read',
      },
      { id: 'c', name: 'Tuck', note: 'Morph’s row, gone as you read on, back as the lens as soon as you scroll up' },
      { id: 'd', name: 'Where', note: 'Morph’s lens saying which section you’re in, a hairline for how far down the page' },
      { id: 'e', name: 'Corners', note: 'Morph’s row leaving only the mark and Download, each at its corner, once you read on' },
    ],
  },
} as const

type Key = keyof typeof GROUPS
/** The nav, in one of the lab's looks: morph, notch, tuck, where or corners. */
export type NavPick = 'a' | 'b' | 'c' | 'd' | 'e'
/** The texture under the page: plain, grain, rules or hatch. */
export type TexturePick = 'f' | 'g' | 'h' | 'i'
/** The style the review's steps are drawn in: print, soft, tile, clay or line. */
export type DrawnPick = 'j' | 'k' | 'l' | 'm' | 'n'
interface Picked {
  review: ReviewTake
  steps: StepsLook
  drawn: DrawnPick
  texture: TexturePick
  nav: NavPick
}
const FIRST: Picked = { review: '7', steps: '2', drawn: 'l', texture: 'f', nav: 'a' }
const KEYS = Object.keys(GROUPS) as Key[]

const groupOf = (v: string): Key | undefined => KEYS.find((k) => GROUPS[k].options.some((o) => o.id === v))
const asked = (key: Key) => (typeof window === 'undefined' ? null : new URLSearchParams(window.location.search).get(key))
/** `picked` with `v` the pick of whichever group it is an option of. */
const withPick = (picked: Picked, v: string): Picked => {
  const k = groupOf(v)
  return k ? ({ ...picked, [k]: v } as Picked) : picked
}

export function useLab() {
  const [picked, setPicked] = useState<Picked>(() =>
    KEYS.reduce((was, k) => {
      const v = asked(k)
      return v && groupOf(v) === k ? withPick(was, v) : was
    }, FIRST),
  )

  useEffect(() => {
    const url = new URL(window.location.href)
    for (const k of KEYS) url.searchParams.set(k, picked[k])
    for (const old of ['features', 'frame', 'foot', 'phone', 'systems', 'menu', 'discord', 'pocket']) url.searchParams.delete(old)
    window.history.replaceState(null, '', url)
  }, [picked])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own, keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const key = e.key.toLowerCase()
      if (!groupOf(key)) return
      setPicked((was) => withPick(was, key))
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return { ...picked, pick: (v: string) => setPicked((was) => withPick(was, v)) }
}

export function LabBar(lab: ReturnType<typeof useLab>) {
  return (
    <div
      className={s.bar}
      role="group"
      aria-label="Directions for the review, its steps and their drawings, the page’s texture and the nav (prototype)"
    >
      {KEYS.map((k, i) => (
        <span key={k} className={s.group}>
          {i > 0 && <span className={s.rule} aria-hidden="true" />}
          <span className={s.name}>{GROUPS[k].name}</span>
          {GROUPS[k].options.map((d) => (
            <button
              key={d.id}
              type="button"
              className={s.option}
              aria-pressed={d.id === lab[k]}
              title={d.note}
              onClick={() => lab.pick(d.id)}
            >
              <kbd>{d.id.toUpperCase()}</kbd>
              <span>{d.name}</span>
            </button>
          ))}
        </span>
      ))}
    </div>
  )
}
