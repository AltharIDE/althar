import { useEffect, useState } from 'react'

import s from './LabBar.module.css'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * the hero's foot (1 to 4) and the features after it (A to C), by its
 * buttons or those keys. The address keeps both (`?foot=2&features=b`), so a
 * reload or a shared link opens on them.
 */

export const FEET = [
  { id: '1', name: 'Columns', note: 'Where it runs, and the agents with any that speaks ACP, in two columns' },
  { id: '2', name: 'Facts', note: 'Three facts in large type: free and open source, three systems, any ACP agent' },
  { id: '3', name: 'Line-up', note: 'The agents in one row, any ACP agent at its end, one line under them' },
  { id: '4', name: 'None', note: 'No foot: the hero ends at its window' },
] as const
export type FootId = (typeof FEET)[number]['id']

export const TAKES = [
  { id: 'a', name: 'Look closer', note: 'Real screens, and a glass that shows them close, stop by stop' },
  { id: 'b', name: 'In a sentence', note: 'What Althar does in one paragraph; each phrase shows its part of the app' },
  { id: 'c', name: 'The desk', note: 'Every surface of the app as windows on a desk, one brought forward at a time' },
] as const
export type TakeId = (typeof TAKES)[number]['id']

const isFoot = (v: string | null): v is FootId => FEET.some((d) => d.id === v)
const isTake = (v: string | null): v is TakeId => TAKES.some((d) => d.id === v)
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

  useEffect(() => {
    const url = new URL(window.location.href)
    url.searchParams.set('foot', foot)
    url.searchParams.set('features', take)
    window.history.replaceState(null, '', url)
  }, [foot, take])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own, keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const key = e.key.toLowerCase()
      if (isFoot(key)) setFoot(key)
      else if (isTake(key)) setTake(key)
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return { foot, setFoot, take, setTake }
}

export function LabBar({ foot, setFoot, take, setTake }: ReturnType<typeof useLab>) {
  return (
    <div className={s.bar} role="group" aria-label="Directions for the hero's foot and the features (prototype)">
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
    </div>
  )
}
