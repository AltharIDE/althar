import { useEffect, useState } from 'react'

import s from './LabBar.module.css'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * the hero's foot (1 to 8), the phone app's section (X to Z) and the
 * community section (A to C), by its buttons or those keys. The address
 * keeps them (`?foot=2&phone=y&discord=b`), so a reload or a shared link
 * opens on them.
 */

export const FEET = [
  { id: '1', name: 'Marks', note: 'One row of marks, the agents then the systems, a word over each' },
  { id: '2', name: 'Tiles', note: 'The agents as tiles, as their apps’ icons stand, the systems apart' },
  { id: '3', name: 'Arc', note: 'The agents on an arc over Althar’s mark' },
  { id: '4', name: 'None', note: 'No foot: the hero ends at its window' },
  { id: '5', name: 'Stack', note: 'The marks overlapping in one short line, a few words, then the systems' },
  { id: '6', name: 'Dock', note: 'The marks as apps on a glass shelf, swelling under the pointer' },
  { id: '7', name: 'Wires', note: 'Each mark wired into Althar’s, as the features draw' },
  { id: '8', name: 'Drift', note: 'The marks and their names drifting slowly by' },
] as const
export type FootId = (typeof FEET)[number]['id']

export const PHONES = [
  { id: 'x', name: 'Light', note: 'The words over the phone standing in Aurora’s light, its notifications beside it' },
  { id: 'y', name: 'Cobalt', note: 'One band of Althar’s blue, the phone rising out of its foot' },
  { id: 'z', name: 'Trio', note: 'Three of its screens fanned, a word on each' },
] as const
export type PhoneId = (typeof PHONES)[number]['id']

export const DISCORDS = [
  { id: 'a', name: 'Conversation', note: '#general alone, a message landing at a time, as one white card' },
  { id: 'b', name: 'Answers', note: 'Three questions people ask, each with the team’s answer' },
  { id: 'c', name: 'Rooms', note: 'The channels, each with what it’s for, office hours to book' },
] as const
export type DiscordId = (typeof DISCORDS)[number]['id']

const isFoot = (v: string | null): v is FootId => FEET.some((d) => d.id === v)
const isPhone = (v: string | null): v is PhoneId => PHONES.some((d) => d.id === v)
const isDiscord = (v: string | null): v is DiscordId => DISCORDS.some((d) => d.id === v)
const asked = (key: string) => (typeof window === 'undefined' ? null : new URLSearchParams(window.location.search).get(key))

export function useLab() {
  const [foot, setFoot] = useState<FootId>(() => {
    const v = asked('foot')
    return isFoot(v) ? v : '1'
  })
  const [phone, setPhone] = useState<PhoneId>(() => {
    const v = asked('phone')
    return isPhone(v) ? v : 'x'
  })
  const [discord, setDiscord] = useState<DiscordId>(() => {
    const v = asked('discord')
    return isDiscord(v) ? v : 'a'
  })

  useEffect(() => {
    const url = new URL(window.location.href)
    url.searchParams.set('foot', foot)
    url.searchParams.set('phone', phone)
    url.searchParams.set('discord', discord)
    for (const old of ['features', 'frame']) url.searchParams.delete(old)
    window.history.replaceState(null, '', url)
  }, [foot, phone, discord])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own, keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const key = e.key.toLowerCase()
      if (isFoot(key)) setFoot(key)
      else if (isPhone(key)) setPhone(key)
      else if (isDiscord(key)) setDiscord(key)
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return { foot, setFoot, phone, setPhone, discord, setDiscord }
}

export function LabBar({ foot, setFoot, phone, setPhone, discord, setDiscord }: ReturnType<typeof useLab>) {
  return (
    <div className={s.bar} role="group" aria-label="Directions for the hero's foot, the phone app and the community section (prototype)">
      <span className={s.name}>Foot</span>
      {FEET.map((d) => (
        <button key={d.id} type="button" className={s.option} aria-pressed={d.id === foot} title={d.note} onClick={() => setFoot(d.id)}>
          <kbd>{d.id}</kbd>
          <span>{d.name}</span>
        </button>
      ))}
      <span className={s.rule} aria-hidden="true" />
      <span className={s.name}>Phone</span>
      {PHONES.map((d) => (
        <button key={d.id} type="button" className={s.option} aria-pressed={d.id === phone} title={d.note} onClick={() => setPhone(d.id)}>
          <kbd>{d.id.toUpperCase()}</kbd>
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
