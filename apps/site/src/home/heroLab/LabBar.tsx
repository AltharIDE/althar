import { useEffect, useState, useSyncExternalStore } from 'react'

import { detectOs, type Os } from '../../shared/OsMark'
import s from './LabBar.module.css'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * the community's section (A to E), a texture under the page (F to I) and
 * the system the page is read on, for
 * where Althar stays in reach (M, N, W, L: a Mac, a Mac without a notch,
 * Windows, Linux), by its buttons or those keys. The system starts as the
 * one the page is read on. The address keeps them (`?community=a&texture=f&system=w`),
 * so a reload or a shared link opens on them. Short of room, it goes onto
 * another line, a group whole.
 */

const GROUPS = {
  community: {
    name: 'Community',
    options: [
      { id: 'a', name: 'Line', note: 'As it is: one line between two hairlines' },
      { id: 'b', name: 'Channels', note: 'What’s in the server, as its channels, each a line to it' },
      { id: 'c', name: 'Shipped', note: 'What people asked for there, and the release it shipped in' },
      { id: 'd', name: 'Cursors', note: 'The people in it, as cursors on a canvas round the heading, yours with them' },
      { id: 'e', name: 'Hours', note: 'Twenty minutes with the two who make it, as a booking card' },
    ],
  },
  texture: {
    name: 'Texture',
    options: [
      { id: 'f', name: 'Plain', note: 'As it is' },
      { id: 'g', name: 'Grain', note: 'The paper’s tooth: a fine grain over the whole page' },
      { id: 'h', name: 'Rules', note: 'The page as a sheet: hairlines down the measure, a ruled cross at each section’s head, its number' },
      { id: 'i', name: 'Folio', note: 'The rules’ numbers without the drawing: each section’s number and name, as a book’s running head' },
    ],
  },
  system: {
    name: 'System',
    options: [
      { id: 'm', name: 'Mac', note: 'Round the notch, over the browser' },
      { id: 'n', name: 'No notch', note: 'A Mac without a notch: in the menu bar' },
      { id: 'w', name: 'Windows', note: 'In the system tray, beside the clock' },
      { id: 'l', name: 'Linux', note: 'In the tray at the end of the top bar' },
    ],
  },
} as const

type Key = keyof typeof GROUPS
/** The community's section: line, channels, shipped, cursors or hours. */
export type CommunityPick = 'a' | 'b' | 'c' | 'd' | 'e'
/** The texture under the page: plain, grain, rules or folio. */
export type TexturePick = 'f' | 'g' | 'h' | 'i'
/** The system the page is read on: a Mac, a Mac without a notch, Windows, Linux. */
export type SystemPick = 'm' | 'n' | 'w' | 'l'
interface Picked {
  community: CommunityPick
  texture: TexturePick
  /** Unpicked, the one the page is read on. */
  system?: SystemPick
}
const FIRST: Picked = { community: 'a', texture: 'f' }
/** The page's own system, as the lab's key: a Mac's has a notch, as most now do. */
const SYSTEM: Record<Os, SystemPick> = { mac: 'm', windows: 'w', linux: 'l' }
const KEYS = Object.keys(GROUPS) as Key[]

/** The system never changes under the page: nothing to watch. */
const unwatched = () => () => {}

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

  // The system the page is read on: none in the prerender, so the page there is a Mac's, and the browser's own once it's in it.
  const os = useSyncExternalStore(unwatched, detectOs, () => null)
  const system = picked.system ?? (os ? SYSTEM[os] : 'm')

  useEffect(() => {
    const url = new URL(window.location.href)
    for (const k of KEYS) {
      const v = picked[k]
      if (v) url.searchParams.set(k, v)
      else url.searchParams.delete(k)
    }
    for (const old of ['features', 'frame', 'foot', 'phone', 'systems', 'menu', 'discord', 'pocket', 'review', 'drawn', 'canvas'])
      url.searchParams.delete(old)
    for (const old of ['steps', 'nav', 'tilt', 'link']) url.searchParams.delete(old)
    window.history.replaceState(null, '', url)
  }, [picked])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, moving through a control of the page's own, or looking through a screen opened larger keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"], dialog')) return
      const key = e.key.toLowerCase()
      if (!groupOf(key)) return
      setPicked((was) => withPick(was, key))
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return { ...picked, system, pick: (v: string) => setPicked((was) => withPick(was, v)) }
}

export function LabBar(lab: ReturnType<typeof useLab>) {
  return (
    <div
      className={s.bar}
      role="group"
      aria-label="Directions for the community, the page’s texture and the system it’s read on (prototype)"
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
