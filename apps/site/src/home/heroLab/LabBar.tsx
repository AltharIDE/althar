import { useEffect, useState } from 'react'

import s from './LabBar.module.css'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * the hero's foot (1 to 4) and the community section (A to C), by its
 * buttons or those keys. The address keeps both (`?foot=2&discord=b`), so a
 * reload or a shared link opens on them.
 */

export const FEET = [
  { id: '1', name: 'Marks', note: 'One row of marks, the agents then the systems, a word over each' },
  { id: '2', name: 'Tiles', note: 'The agents as tiles, as their apps’ icons stand, the systems apart' },
  { id: '3', name: 'Arc', note: 'The agents on an arc over Althar’s mark' },
  { id: '4', name: 'None', note: 'No foot: the hero ends at its window' },
] as const
export type FootId = (typeof FEET)[number]['id']

export const DISCORDS = [
  { id: 'a', name: 'Conversation', note: '#general alone, a message landing at a time, as one white card' },
  { id: 'b', name: 'Answers', note: 'Three questions people ask, each with the team’s answer' },
  { id: 'c', name: 'Rooms', note: 'The channels, each with what it’s for, office hours to book' },
] as const
export type DiscordId = (typeof DISCORDS)[number]['id']

const isFoot = (v: string | null): v is FootId => FEET.some((d) => d.id === v)
const isDiscord = (v: string | null): v is DiscordId => DISCORDS.some((d) => d.id === v)
const asked = (key: string) => (typeof window === 'undefined' ? null : new URLSearchParams(window.location.search).get(key))

export function useLab() {
  const [foot, setFoot] = useState<FootId>(() => {
    const v = asked('foot')
    return isFoot(v) ? v : '1'
  })
  const [discord, setDiscord] = useState<DiscordId>(() => {
    const v = asked('discord')
    return isDiscord(v) ? v : 'a'
  })

  useEffect(() => {
    const url = new URL(window.location.href)
    url.searchParams.set('foot', foot)
    url.searchParams.set('discord', discord)
    for (const old of ['features', 'frame']) url.searchParams.delete(old)
    window.history.replaceState(null, '', url)
  }, [foot, discord])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own, keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const key = e.key.toLowerCase()
      if (isFoot(key)) setFoot(key)
      else if (isDiscord(key)) setDiscord(key)
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return { foot, setFoot, discord, setDiscord }
}

export function LabBar({ foot, setFoot, discord, setDiscord }: ReturnType<typeof useLab>) {
  return (
    <div className={s.bar} role="group" aria-label="Directions for the hero's foot and the community section (prototype)">
      <span className={s.name}>Foot</span>
      {FEET.map((d) => (
        <button key={d.id} type="button" className={s.option} aria-pressed={d.id === foot} title={d.note} onClick={() => setFoot(d.id)}>
          <kbd>{d.id}</kbd>
          <span>{d.name}</span>
        </button>
      ))}
      <span className={s.rule} aria-hidden="true" />
      <span className={s.name}>Discord</span>
      {DISCORDS.map((d) => (
        <button
          key={d.id}
          type="button"
          className={s.option}
          aria-pressed={d.id === discord}
          title={d.note}
          onClick={() => setDiscord(d.id)}
        >
          <kbd>{d.id.toUpperCase()}</kbd>
          <span>{d.name}</span>
        </button>
      ))}
    </div>
  )
}
