import { useEffect, useState } from 'react'

import { DayAndNight } from './DayAndNight'
import { Daylight } from './Daylight'
import s from './FeaturesLab.module.css'
import { NightShift } from './NightShift'

/*
 * PROTOTYPE (heroLab): the section after the redesign's first screen, the
 * features, in three concepts a bar along the window's foot swaps in place:
 * press its letters, or A, B and C (or the arrows) on the keyboard. The
 * address keeps which (`?features=b`), so a reload or a shared link opens on
 * it. Each nods to the changelog's night in its own measure: a few dark tiles,
 * a whole band of night, or the night as the engineers' half.
 */

const CONCEPTS = [
  { id: 'a', name: 'Bento', note: "The earlier page's twelve tiles, in daylight, a few of them at night" },
  { id: 'b', name: 'Night shift', note: "A band of the changelog's night: the app live in its dark theme, four stops on a log" },
  { id: 'c', name: 'Day and night', note: "Designers' features by day, engineers' by night, the app live on each side" },
] as const
type Id = (typeof CONCEPTS)[number]['id']

const isId = (v: string | null): v is Id => CONCEPTS.some((d) => d.id === v)

function fromAddress(): Id {
  if (typeof window === 'undefined') return 'a'
  const v = new URLSearchParams(window.location.search).get('features')
  return isId(v) ? v : 'a'
}

export function FeaturesLab() {
  const [on, setOn] = useState<Id>(fromAddress)

  useEffect(() => {
    const url = new URL(window.location.href)
    url.searchParams.set('features', on)
    window.history.replaceState(null, '', url)
  }, [on])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own, keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const i = CONCEPTS.findIndex((d) => d.id === on)
      const key = e.key.toLowerCase()
      let next: Id | undefined
      if (isId(key)) next = key
      else if (key >= '1' && key <= String(CONCEPTS.length)) next = CONCEPTS[Number(key) - 1]!.id
      else if (e.key === 'ArrowRight') next = CONCEPTS[(i + 1) % CONCEPTS.length]!.id
      else if (e.key === 'ArrowLeft') next = CONCEPTS[(i - 1 + CONCEPTS.length) % CONCEPTS.length]!.id
      if (!next) return
      e.preventDefault()
      setOn(next)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [on])

  return (
    <>
      {on === 'a' && <Daylight />}
      {on === 'b' && <NightShift />}
      {on === 'c' && <DayAndNight />}
      <div className={s.bar} role="group" aria-label="Concepts for the features section (prototype)">
        <span className={s.name}>Features</span>
        {CONCEPTS.map((d) => (
          <button key={d.id} type="button" className={s.option} aria-pressed={d.id === on} title={d.note} onClick={() => setOn(d.id)}>
            <kbd>{d.id.toUpperCase()}</kbd>
            <span>{d.name}</span>
          </button>
        ))}
        <span className={s.keys}>A · B · C or ← →</span>
      </div>
    </>
  )
}
