import { useEffect, useState } from 'react'

import { Explained } from './Explained'
import s from './FeaturesLab.module.css'
import { FlightLog } from './FlightLog'
import { Questions } from './Questions'
import { Spreads } from './Spreads'

/*
 * PROTOTYPE (heroLab): the section after the redesign's first screen, the
 * features, in four takes a bar along the window's foot swaps in place:
 * press its letters, or A to D (or the arrows) on the keyboard. The address
 * keeps which (`?features=b`), so a reload or a shared link opens on it. All
 * four stay on the paper, the app and its drawings in their light theme; the
 * last draws the changelog's night by day.
 */

const CONCEPTS = [
  { id: 'a', name: 'Questions', note: 'What people ask in their first hour, one open at a time, its drawing beside them' },
  { id: 'b', name: 'Spreads', note: 'Four features given a row each, turning sides, then the rest in words' },
  { id: 'c', name: 'Explained', note: 'The app as a drawing in a manual: five numbered parts and their key' },
  { id: 'd', name: 'Flight log', note: "The changelog's night by day: the latest releases' highlights down its rail" },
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
      {on === 'a' && <Questions />}
      {on === 'b' && <Spreads />}
      {on === 'c' && <Explained />}
      {on === 'd' && <FlightLog />}
      <div className={s.bar} role="group" aria-label="Concepts for the features section (prototype)">
        <span className={s.name}>Features</span>
        {CONCEPTS.map((d) => (
          <button key={d.id} type="button" className={s.option} aria-pressed={d.id === on} title={d.note} onClick={() => setOn(d.id)}>
            <kbd>{d.id.toUpperCase()}</kbd>
            <span>{d.name}</span>
          </button>
        ))}
        <span className={s.keys}>A – D or ← →</span>
      </div>
    </>
  )
}
