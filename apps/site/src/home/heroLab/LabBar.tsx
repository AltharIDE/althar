import { useEffect, useState } from 'react'

import s from './LabBar.module.css'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * how the review shows that copy and pasting is over (1 to 4) and the
 * community section (A to H), by its buttons or those keys. The address
 * keeps both (`?review=2&discord=f`), so a reload or a shared link opens on
 * them.
 */

export const REVIEWS = [
  { id: '1', name: 'Graph', note: 'The app’s step graph of one task, playing once as it comes into view' },
  { id: '2', name: 'Relay', note: 'Each hand-off through you today, beside the same hand-offs between the agents' },
  { id: '3', name: 'Arrives', note: 'What reaches you, the board’s ready card, and how it got there' },
  { id: '4', name: 'Exchange', note: 'The review in the agents’ own words, as the task’s thread has it' },
] as const
export type ReviewId = (typeof REVIEWS)[number]['id']

export const DISCORDS = [
  { id: 'a', name: 'Server', note: 'The server as its window shows it: the rooms, #general, who’s there' },
  { id: 'b', name: 'Releases', note: '#announcements with the last releases as they were posted, what each changed' },
  { id: 'c', name: 'Help', note: 'What people asked in #help, each opening on the team’s answer' },
  { id: 'd', name: 'Office hours', note: 'Twenty minutes with Balazs and Niko: the time where they are, what to bring' },
  { id: 'e', name: 'Line', note: 'One line on the paper: the mark, the words, two links' },
  { id: 'f', name: 'Note', note: 'A few words from Balazs and Niko, signed' },
  { id: 'g', name: 'Latest', note: 'The last release as #announcements posted it, one slim card' },
  { id: 'h', name: 'Rooms', note: 'Where to go for what, a row a room' },
] as const
export type DiscordId = (typeof DISCORDS)[number]['id']

const isReview = (v: string | null): v is ReviewId => REVIEWS.some((d) => d.id === v)
const isDiscord = (v: string | null): v is DiscordId => DISCORDS.some((d) => d.id === v)
const asked = (key: string) => (typeof window === 'undefined' ? null : new URLSearchParams(window.location.search).get(key))

export function useLab() {
  const [review, setReview] = useState<ReviewId>(() => {
    const v = asked('review')
    return isReview(v) ? v : '1'
  })
  const [discord, setDiscord] = useState<DiscordId>(() => {
    const v = asked('discord')
    return isDiscord(v) ? v : 'a'
  })

  useEffect(() => {
    const url = new URL(window.location.href)
    url.searchParams.set('review', review)
    url.searchParams.set('discord', discord)
    for (const old of ['features', 'frame', 'foot', 'phone', 'systems', 'menu']) url.searchParams.delete(old)
    window.history.replaceState(null, '', url)
  }, [review, discord])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own, keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const key = e.key.toLowerCase()
      if (isReview(key)) setReview(key)
      else if (isDiscord(key)) setDiscord(key)
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return { review, setReview, discord, setDiscord }
}

export function LabBar({ review, setReview, discord, setDiscord }: ReturnType<typeof useLab>) {
  return (
    <div className={s.bar} role="group" aria-label="Directions for the review and the community section (prototype)">
      <span className={s.name}>Review</span>
      {REVIEWS.map((d) => (
        <button key={d.id} type="button" className={s.option} aria-pressed={d.id === review} title={d.note} onClick={() => setReview(d.id)}>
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
