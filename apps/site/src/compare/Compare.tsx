import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { type ComponentType, useEffect, useState } from 'react'

import { type Comparison, LONGEST, T3_CODE } from '../content/compare'
import { Jobs } from './Jobs'
import { Ledger } from './Ledger'
import { Patch } from './Patch'
import { ProtoBar } from './ProtoBar'
import { Verdict } from './Verdict'

/*
 * A prototype: four ways to lay out a page that sets Althar beside another
 * tool, each drawn from the same content (content/compare.ts), here T3
 * Code's. A bar along the foot swaps between them in place (A to D, by key
 * too), and tries each with the longest names. One direction stays; the
 * others, the bar and this file go once it is picked (DESIGN.md, Designing).
 * In development only (app/App.tsx).
 */

export type Direction = 'a' | 'b' | 'c' | 'd'

export const DIRECTIONS: readonly { id: Direction; name: string; page: ComponentType<{ c: Comparison }> }[] = [
  { id: 'a', name: 'Ledger', page: Ledger },
  { id: 'b', name: 'Verdict', page: Verdict },
  { id: 'c', name: 'Same jobs', page: Jobs },
  { id: 'd', name: 'Patch', page: Patch },
]

const isDirection = (id: string): id is Direction => DIRECTIONS.some((d) => d.id === id)

export function Compare() {
  // The prerender has no window: it draws the first direction, and the browser the one its address names.
  const [dir, setDir] = useState<Direction>('a')
  const [longest, setLongest] = useState(false)

  useEffect(() => {
    // Any other fragment is a place in the page, and leaves the direction as it is.
    const follow = () => {
      const id = window.location.hash.replace(/^#/, '')
      if (isDirection(id)) setDir(id)
    }
    follow()
    window.addEventListener('hashchange', follow)
    return () => window.removeEventListener('hashchange', follow)
  }, [])

  const show = (next: Direction) => {
    setDir(next)
    window.history.replaceState(null, '', `#${next}`)
    window.scrollTo(0, 0)
  }

  // A to D (or 1 to 4) swaps the direction, L the longest names; never while a field has the keys.
  useEffect(() => {
    const on = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey || (e.target as Element | null)?.closest('input, textarea, [contenteditable]')) return
      const key = e.key.toLowerCase()
      const next = isDirection(key) ? key : DIRECTIONS[Number(key) - 1]?.id
      if (next) show(next)
      else if (key === 'l') setLongest((on) => !on)
    }
    window.addEventListener('keydown', on)
    return () => window.removeEventListener('keydown', on)
  }, [])

  const Page = DIRECTIONS.find((d) => d.id === dir)?.page ?? Ledger
  return (
    <>
      <Page key={dir} c={longest ? LONGEST : T3_CODE} />
      <ProtoBar dir={dir} onDir={show} longest={longest} onLongest={setLongest} />
    </>
  )
}
