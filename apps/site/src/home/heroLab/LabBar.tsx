import { useEffect, useState } from 'react'

import { cx } from '../../lib/cx'
import s from './LabBar.module.css'
import type { StepsLook } from './sections/Steps'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * the review's three steps under its graph (1 to 4), a texture under the
 * page (F to I), the nav (A to E), the phone app's tilt (J, K) and how
 * Drawn's three steps are linked (L to R) and the design section (S to U),
 * by its buttons or those keys. The address keeps them all
 * (`?steps=2&texture=g&nav=a&tilt=j&link=m&canvas=s`), so a reload or a
 * shared link opens on them. Short of room, it goes onto another line, a
 * group whole; over the dock, it stands above it.
 */

const GROUPS = {
  steps: {
    name: 'Steps',
    options: [
      { id: '1', name: 'Words', note: 'As it was: three columns of a name and two lines' },
      { id: '2', name: 'Drawn', note: 'Each step an isometric drawing as tiles, in a short frame, a name and a line under it' },
      { id: '3', name: 'In step', note: 'The names on a rail under the graph, each lit while the graph is at it' },
      { id: '4', name: 'Beside', note: 'The drawings stacked down beside the heading, nothing under the graph' },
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
        name: 'Rail',
        note: 'The app’s rail down the left, in the page’s margin: the pages as icons, each naming itself pointed at',
      },
      { id: 'c', name: 'Tabs', note: 'The app’s own bar of tabs across the top, the page you’re on a sheet lifted off it' },
      { id: 'd', name: 'Command', note: 'One field for the whole site: ⌘K or / from anywhere, type, Enter' },
      { id: 'e', name: 'Dock', note: 'A dock over the window’s foot and nothing across the top; on a phone, an app’s tabs' },
    ],
  },
  tilt: {
    name: 'Tilt',
    options: [
      { id: 'j', name: 'Cards', note: 'The phone app’s notifications tipped back and turned toward the phone, the phone straight on' },
      {
        id: 'k',
        name: 'Scene',
        note: 'The phone and its notifications turned together, as one photograph of them, they floating in front',
      },
    ],
  },
  link: {
    name: 'Link',
    options: [
      { id: 'l', name: 'Apart', note: 'Drawn’s three steps as they are, each in its own frame' },
      { id: 'm', name: 'Wire', note: 'The drawings’ own wire carried on from one to the next, lit as the change goes along it' },
      { id: 'n', name: 'Ground', note: 'The three frames one surface, a light under the step at work moving along it' },
      { id: 'o', name: 'Joins', note: 'A node in each gap between the frames, lighting as the change is handed through it' },
      { id: 'p', name: 'Carried', note: 'The change itself, a small tile, lifted over into the next drawing as it’s handed on' },
      { id: 'q', name: 'Track', note: 'One ground with a groove along it under the drawings, filling as far as the graph has got' },
      { id: 'r', name: 'Stepper', note: 'The three numbered on a rail along the frames’ tops, filling as the change is handed on' },
    ],
  },
  canvas: {
    name: 'Design',
    options: [
      { id: 's', name: 'Canvas', note: 'The composer on a canvas, the pages its agents drew, a note and three cursors round it' },
      { id: 't', name: 'Point', note: 'The app’s canvas on its floor: point at the headline, say it, and the agent draws v2' },
      { id: 'u', name: 'Wall', note: 'A wall of boards round the heading, comments and arrows on it, the nearest out of focus' },
    ],
  },
} as const

type Key = keyof typeof GROUPS
/** The nav, in one of the lab's looks: morph, rail, tabs, command or dock. */
export type NavPick = 'a' | 'b' | 'c' | 'd' | 'e'
/** The texture under the page: plain, grain, rules or hatch. */
export type TexturePick = 'f' | 'g' | 'h' | 'i'
/** The phone app's tilt: the cards alone, or the whole scene. */
export type TiltPick = 'j' | 'k'
/** How Drawn's three steps are linked: apart, a wire, one ground, joins, carried, a track, a stepper. */
export type LinkPick = 'l' | 'm' | 'n' | 'o' | 'p' | 'q' | 'r'
/** The design section: a canvas, pointing at one, a wall. */
export type CanvasPick = 's' | 't' | 'u'
interface Picked {
  steps: StepsLook
  texture: TexturePick
  nav: NavPick
  tilt: TiltPick
  link: LinkPick
  canvas: CanvasPick
}
const FIRST: Picked = { steps: '2', texture: 'f', nav: 'a', tilt: 'j', link: 'l', canvas: 's' }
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
    for (const old of ['features', 'frame', 'foot', 'phone', 'systems', 'menu', 'discord', 'pocket', 'review', 'drawn'])
      url.searchParams.delete(old)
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
      className={cx(s.bar, lab.nav === 'e' && s.raised)}
      role="group"
      aria-label="Directions for the review’s steps, the page’s texture, the nav, the phone app’s tilt, how the steps are linked and the design section (prototype)"
    >
      {KEYS.map((k) => (
        <span key={k} className={s.group}>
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
