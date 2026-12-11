import { useEffect, useState } from 'react'

import s from './LabBar.module.css'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * where the page says the systems Althar runs on (1 to 5) and the community
 * section (A to C), by its buttons or those keys. The address keeps both
 * (`?systems=2&discord=b`), so a reload or a shared link opens on them.
 */

export const SYSTEMS = [
  { id: '1', name: 'Window', note: 'The hero’s window in the frame it has on your system, a switch on the light for the others' },
  { id: '2', name: 'Menu', note: 'The download button splits, its chevron opening every build and Homebrew’s line' },
  { id: '3', name: 'Under', note: 'A line under the hero’s buttons naming the systems you aren’t on' },
  { id: '4', name: 'Line', note: 'The hero’s line ends on the three, each with its mark' },
  { id: '5', name: 'End', note: 'Every system’s builds under the download at the page’s end' },
] as const
export type SystemsId = (typeof SYSTEMS)[number]['id']

export const DISCORDS = [
  { id: 'a', name: 'Wall', note: 'Questions and the team’s answers drifting by, the rooms going the other way' },
  { id: 'b', name: 'Doors', note: 'Two ways to talk to the people who build it: the chat, and twenty minutes face to face' },
  { id: 'c', name: 'Ask', note: 'A box asking the people who build it, a real question typed into it and answered' },
] as const
export type DiscordId = (typeof DISCORDS)[number]['id']

const isSystems = (v: string | null): v is SystemsId => SYSTEMS.some((d) => d.id === v)
const isDiscord = (v: string | null): v is DiscordId => DISCORDS.some((d) => d.id === v)
const asked = (key: string) => (typeof window === 'undefined' ? null : new URLSearchParams(window.location.search).get(key))

export function useLab() {
  const [systems, setSystems] = useState<SystemsId>(() => {
    const v = asked('systems')
    return isSystems(v) ? v : '1'
  })
  const [discord, setDiscord] = useState<DiscordId>(() => {
    const v = asked('discord')
    return isDiscord(v) ? v : 'a'
  })

  useEffect(() => {
    const url = new URL(window.location.href)
    url.searchParams.set('systems', systems)
    url.searchParams.set('discord', discord)
    for (const old of ['features', 'frame', 'foot', 'phone']) url.searchParams.delete(old)
    window.history.replaceState(null, '', url)
  }, [systems, discord])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own, keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const key = e.key.toLowerCase()
      if (isSystems(key)) setSystems(key)
      else if (isDiscord(key)) setDiscord(key)
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return { systems, setSystems, discord, setDiscord }
}

export function LabBar({ systems, setSystems, discord, setDiscord }: ReturnType<typeof useLab>) {
  return (
    <div className={s.bar} role="group" aria-label="Directions for the systems and the community section (prototype)">
      <span className={s.name}>Systems</span>
      {SYSTEMS.map((d) => (
        <button
          key={d.id}
          type="button"
          className={s.option}
          aria-pressed={d.id === systems}
          title={d.note}
          onClick={() => setSystems(d.id)}
        >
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
