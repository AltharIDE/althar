import { type ReactNode, useEffect, useState } from 'react'

import { FEET, type FootId } from './Foot'
import { HeroB } from './HeroB'
import s from './HeroLab.module.css'

/*
 * PROTOTYPE (heroLab): the first screen on the real page, the rest of it as
 * it was. Round three: B ("Roles") is the hero, and a bar along the foot of
 * the window swaps the directions for its foot in place: press its numbers,
 * or 1 to 8 (or the arrows) on the keyboard. The address keeps which
 * (`?foot=2`), so a reload or a shared link opens on it. Rounds one and two
 * (A and C too) are in the branch's history. Delete this folder once a
 * direction is picked to build.
 */

const isId = (v: string | null): v is FootId => FEET.some((d) => d.id === v)

function fromAddress(): FootId {
  if (typeof window === 'undefined') return '1'
  const v = new URLSearchParams(window.location.search).get('foot')
  return isId(v) ? v : '1'
}

export function HeroLab({ nav }: { nav?: ReactNode }) {
  const [on, setOn] = useState<FootId>(fromAddress)

  useEffect(() => {
    const url = new URL(window.location.href)
    url.searchParams.delete('hero')
    url.searchParams.set('foot', on)
    window.history.replaceState(null, '', url)
  }, [on])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own (the desk's screens), keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const i = FEET.findIndex((d) => d.id === on)
      let next: FootId | undefined
      if (isId(e.key)) next = e.key
      else if (e.key === 'ArrowRight') next = FEET[(i + 1) % FEET.length]!.id
      else if (e.key === 'ArrowLeft') next = FEET[(i - 1 + FEET.length) % FEET.length]!.id
      if (!next) return
      e.preventDefault()
      setOn(next)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [on])

  return (
    <>
      <HeroB nav={nav} foot={on} />
      <div className={s.bar} role="group" aria-label="Directions for the hero's foot (prototype)">
        <span className={s.name}>B · Foot</span>
        {FEET.map((d) => (
          <button key={d.id} type="button" className={s.option} aria-pressed={d.id === on} title={d.note} onClick={() => setOn(d.id)}>
            <kbd>{d.id}</kbd>
            <span>{d.name}</span>
          </button>
        ))}
        <span className={s.keys}>1 – {FEET.length} or ← →</span>
      </div>
    </>
  )
}
