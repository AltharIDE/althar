import { type ReactNode, useEffect, useState } from 'react'

import { HeroA } from './HeroA'
import { HeroB } from './HeroB'
import { HeroC } from './HeroC'
import s from './HeroLab.module.css'

/*
 * PROTOTYPE (heroLab): three directions for the first screen, on the real
 * page, the rest of it as it was. A bar along the foot of the window swaps
 * them in place: press its letters, or A, B and C (or 1, 2, 3, or the
 * arrows) on the keyboard. The address keeps which (`?hero=b`), so a reload
 * or a shared link opens on it. Delete this folder once a direction is
 * picked to build.
 */

/* Round two: one layout (round one's C, with B's facts and A's live app, calmer), three ways to choose what it shows and to say who it is for and what it runs. */
const DIRECTIONS = [
  { id: 'a', name: 'Chapters', note: 'Build and Design turn by themselves; agents as marks in the facts' },
  { id: 'b', name: 'Roles', note: 'Built for designers, engineers and design engineers: press one' },
  { id: 'c', name: 'Agents', note: 'Pick the agent that builds it; the task starts over with it' },
] as const
type Id = (typeof DIRECTIONS)[number]['id']

const isId = (v: string | null): v is Id => DIRECTIONS.some((d) => d.id === v)

function fromAddress(): Id {
  if (typeof window === 'undefined') return 'a'
  const v = new URLSearchParams(window.location.search).get('hero')
  return isId(v) ? v : 'a'
}

export function HeroLab({ nav }: { nav?: ReactNode }) {
  const [on, setOn] = useState<Id>(fromAddress)

  useEffect(() => {
    const url = new URL(window.location.href)
    url.searchParams.set('hero', on)
    window.history.replaceState(null, '', url)
  }, [on])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own (the desk's screens), keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const i = DIRECTIONS.findIndex((d) => d.id === on)
      const key = e.key.toLowerCase()
      let next: Id | undefined
      if (isId(key)) next = key
      else if (key >= '1' && key <= String(DIRECTIONS.length)) next = DIRECTIONS[Number(key) - 1]!.id
      else if (e.key === 'ArrowRight') next = DIRECTIONS[(i + 1) % DIRECTIONS.length]!.id
      else if (e.key === 'ArrowLeft') next = DIRECTIONS[(i - 1 + DIRECTIONS.length) % DIRECTIONS.length]!.id
      if (!next) return
      e.preventDefault()
      setOn(next)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [on])

  return (
    <>
      {on === 'a' && <HeroA nav={nav} />}
      {on === 'b' && <HeroB nav={nav} />}
      {on === 'c' && <HeroC nav={nav} />}
      <div className={s.bar} role="group" aria-label="Hero directions (prototype)">
        <span className={s.name}>Hero</span>
        {DIRECTIONS.map((d) => (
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
