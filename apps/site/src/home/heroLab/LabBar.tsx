import { useEffect, useState } from 'react'

import s from './LabBar.module.css'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * what the hero's download menu opens (1 to 4) and the community section (A
 * to D), by its buttons or those keys. The address keeps both
 * (`?menu=2&discord=b`), so a reload or a shared link opens on them.
 */

export const MENUS = [
  { id: '1', name: 'List', note: 'A row a system, its builds as pills, Homebrew’s line under them' },
  { id: '2', name: 'Files', note: 'The release’s name and day, then each file as a row with its kind and size, yours marked' },
  { id: '3', name: 'Columns', note: 'The three systems side by side, each its builds' },
  { id: '4', name: 'Tabs', note: 'The systems as tabs, yours open, its builds big under them' },
] as const
export type MenuId = (typeof MENUS)[number]['id']

export const DISCORDS = [
  { id: 'a', name: 'Server', note: 'The server as its window shows it: the rooms, #general, who’s there' },
  { id: 'b', name: 'Releases', note: '#announcements with the last releases as they were posted, what each changed' },
  { id: 'c', name: 'Help', note: 'What people asked in #help, each opening on the team’s answer' },
  { id: 'd', name: 'Office hours', note: 'Twenty minutes with Balazs and Niko: the time where they are, what to bring' },
] as const
export type DiscordId = (typeof DISCORDS)[number]['id']

const isMenu = (v: string | null): v is MenuId => MENUS.some((d) => d.id === v)
const isDiscord = (v: string | null): v is DiscordId => DISCORDS.some((d) => d.id === v)
const asked = (key: string) => (typeof window === 'undefined' ? null : new URLSearchParams(window.location.search).get(key))

export function useLab() {
  const [menu, setMenu] = useState<MenuId>(() => {
    const v = asked('menu')
    return isMenu(v) ? v : '1'
  })
  const [discord, setDiscord] = useState<DiscordId>(() => {
    const v = asked('discord')
    return isDiscord(v) ? v : 'a'
  })

  useEffect(() => {
    const url = new URL(window.location.href)
    url.searchParams.set('menu', menu)
    url.searchParams.set('discord', discord)
    for (const old of ['features', 'frame', 'foot', 'phone', 'systems']) url.searchParams.delete(old)
    window.history.replaceState(null, '', url)
  }, [menu, discord])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own, keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const key = e.key.toLowerCase()
      if (isMenu(key)) setMenu(key)
      else if (isDiscord(key)) setDiscord(key)
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return { menu, setMenu, discord, setDiscord }
}

export function LabBar({ menu, setMenu, discord, setDiscord }: ReturnType<typeof useLab>) {
  return (
    <div className={s.bar} role="group" aria-label="Directions for the download menu and the community section (prototype)">
      <span className={s.name}>Menu</span>
      {MENUS.map((d) => (
        <button key={d.id} type="button" className={s.option} aria-pressed={d.id === menu} title={d.note} onClick={() => setMenu(d.id)}>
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
