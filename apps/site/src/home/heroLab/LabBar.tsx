import { useEffect, useState } from 'react'

import s from './LabBar.module.css'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * the hero's foot (1 to 4), the features after it (A to F) and the edge of
 * their drawings' frames (X to Z), by its buttons or those keys. The address
 * keeps all three (`?foot=2&features=b&frame=y`), so a reload or a shared
 * link opens on them.
 */

export const FEET = [
  { id: '1', name: 'Marks', note: 'One row of marks, the agents then the systems, a word over each' },
  { id: '2', name: 'Tiles', note: 'The agents as tiles, as their apps’ icons stand, the systems apart' },
  { id: '3', name: 'Arc', note: 'The agents on an arc over Althar’s mark' },
  { id: '4', name: 'None', note: 'No foot: the hero ends at its window' },
] as const
export type FootId = (typeof FEET)[number]['id']

export const TAKES = [
  { id: 'a', name: 'Grid', note: 'All twelve drawings, three to a row, a name and a line under each' },
  { id: 'b', name: 'Lead', note: 'One drawing large, eight smaller four to a row, the last few in words' },
  { id: 'c', name: 'Tabs', note: 'An area at a time, its drawings side by side' },
  { id: 'd', name: 'Index', note: 'The names as a list at the left, the one pressed drawn large at the right' },
  { id: 'e', name: 'Carousel', note: 'One row of the twelve off the right edge, scrolled as the page is' },
  { id: 'f', name: 'Rows', note: 'An area to a row, its name at the left, its drawings across' },
] as const
export type TakeId = (typeof TAKES)[number]['id']

export const FRAMES = [
  { id: 'x', name: 'Flat', note: 'Each drawing on a flat tint a shade under the page, no line, no shadow' },
  { id: 'y', name: 'White', note: 'Each drawing on white, a shade over the page, no line, no shadow' },
  { id: 'z', name: 'Bare', note: 'No frame: the drawings sit on the page itself' },
] as const
export type FrameId = (typeof FRAMES)[number]['id']

const isFoot = (v: string | null): v is FootId => FEET.some((d) => d.id === v)
const isTake = (v: string | null): v is TakeId => TAKES.some((d) => d.id === v)
const isFrame = (v: string | null): v is FrameId => FRAMES.some((d) => d.id === v)
const asked = (key: string) => (typeof window === 'undefined' ? null : new URLSearchParams(window.location.search).get(key))

export function useLab() {
  const [foot, setFoot] = useState<FootId>(() => {
    const v = asked('foot')
    return isFoot(v) ? v : '1'
  })
  const [take, setTake] = useState<TakeId>(() => {
    const v = asked('features')
    return isTake(v) ? v : 'a'
  })
  const [frame, setFrame] = useState<FrameId>(() => {
    const v = asked('frame')
    return isFrame(v) ? v : 'x'
  })

  useEffect(() => {
    const url = new URL(window.location.href)
    url.searchParams.set('foot', foot)
    url.searchParams.set('features', take)
    url.searchParams.set('frame', frame)
    window.history.replaceState(null, '', url)
  }, [foot, take, frame])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own, keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const key = e.key.toLowerCase()
      if (isFoot(key)) setFoot(key)
      else if (isTake(key)) setTake(key)
      else if (isFrame(key)) setFrame(key)
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return { foot, setFoot, take, setTake, frame, setFrame }
}

export function LabBar({ foot, setFoot, take, setTake, frame, setFrame }: ReturnType<typeof useLab>) {
  return (
    <div className={s.bar} role="group" aria-label="Directions for the hero's foot, the features and their frames (prototype)">
      <span className={s.name}>Foot</span>
      {FEET.map((d) => (
        <button key={d.id} type="button" className={s.option} aria-pressed={d.id === foot} title={d.note} onClick={() => setFoot(d.id)}>
          <kbd>{d.id}</kbd>
          <span>{d.name}</span>
        </button>
      ))}
      <span className={s.rule} aria-hidden="true" />
      <span className={s.name}>Features</span>
      {TAKES.map((d) => (
        <button key={d.id} type="button" className={s.option} aria-pressed={d.id === take} title={d.note} onClick={() => setTake(d.id)}>
          <kbd>{d.id.toUpperCase()}</kbd>
          <span>{d.name}</span>
        </button>
      ))}
      <span className={s.rule} aria-hidden="true" />
      <span className={s.name}>Frames</span>
      {FRAMES.map((d) => (
        <button key={d.id} type="button" className={s.option} aria-pressed={d.id === frame} title={d.note} onClick={() => setFrame(d.id)}>
          <kbd>{d.id.toUpperCase()}</kbd>
          <span>{d.name}</span>
        </button>
      ))}
    </div>
  )
}
