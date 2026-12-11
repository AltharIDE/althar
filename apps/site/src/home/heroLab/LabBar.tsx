import { useEffect, useState } from 'react'

import s from './LabBar.module.css'
import type { PocketHead } from './sections/Pocket'
import type { ReviewTake } from './sections/Reviewed'

/*
 * PROTOTYPE (heroLab): the bar along the window's foot that swaps, in place,
 * the phone app's heading (1 to 5), where the review's graph might take the
 * page dark (6 to 9) and the nav (A to E), by its buttons or those keys. The
 * address keeps all three (`?pocket=2&review=8&nav=d`), so a reload or a
 * shared link opens on them.
 */

const GROUPS = {
  pocket: {
    name: 'Pocket',
    options: [
      { id: '1', name: 'Centred', note: 'As it was: the pill, the hero’s size of words, the line and the button over the picture' },
      { id: '2', name: 'Split', note: 'The pill and the words at the left, the line and the button at the right' },
      { id: '3', name: 'Beside', note: 'The words in a column beside the picture' },
      { id: '4', name: 'Inside', note: 'The words in the picture, over the light, the phone at its right' },
      { id: '5', name: 'Quiet', note: 'As the features’ heading is: a small line over it, its size, the button a link' },
    ],
  },
  review: {
    name: 'Review',
    options: [
      { id: '6', name: 'Paper', note: 'The drawn graph on the page’s paper' },
      { id: '7', name: 'Band', note: 'The section a band of the night, edge to edge' },
      { id: '8', name: 'Night', note: 'The whole page goes dark while the section has the window’s middle, then comes back' },
      { id: '9', name: 'Island', note: 'The night as a panel in the paper' },
    ],
  },
  nav: {
    name: 'Nav',
    options: [
      { id: 'a', name: 'Bar', note: 'As it is: the bar across the page’s measure, on frosted paper, the lens only on a phone' },
      { id: 'b', name: 'Lens', note: 'The glass capsule floating under the top edge, at every width' },
      { id: 'c', name: 'Split', note: 'The mark, the pages and the download, each a capsule of its own' },
      { id: 'd', name: 'Morph', note: 'A row across the page at the top, gathering into the lens once you read on' },
      { id: 'e', name: 'Ink', note: 'The lens in graphite' },
    ],
  },
} as const

type Key = keyof typeof GROUPS
/** The nav: the bar as it is, or the lens at every width in one of its looks. */
export type NavPick = 'a' | 'b' | 'c' | 'd' | 'e'
interface Picked {
  pocket: PocketHead
  review: ReviewTake
  nav: NavPick
}
const FIRST: Picked = { pocket: '1', review: '6', nav: 'a' }
const KEYS = Object.keys(GROUPS) as Key[]

const groupOf = (v: string): Key | undefined => KEYS.find((k) => GROUPS[k].options.some((o) => o.id === v))
const asked = (key: Key) => (typeof window === 'undefined' ? null : new URLSearchParams(window.location.search).get(key))
/** `picked` with `v` the pick of whichever group it is an option of. */
const withPick = (picked: Picked, v: string): Picked => {
  const k = groupOf(v)
  return k ? ({ ...picked, [k]: v } as Picked) : picked
}

export function useLab() {
  const [picked, setPicked] = useState<Picked>(() =>
    KEYS.reduce((was, k) => {
      const v = asked(k)
      return v && groupOf(v) === k ? withPick(was, v) : was
    }, FIRST),
  )

  useEffect(() => {
    const url = new URL(window.location.href)
    for (const k of KEYS) url.searchParams.set(k, picked[k])
    for (const old of ['features', 'frame', 'foot', 'phone', 'systems', 'menu', 'discord']) url.searchParams.delete(old)
    window.history.replaceState(null, '', url)
  }, [picked])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return
      const at = e.target as HTMLElement | null
      // Typing, or moving through a control of the page's own, keeps its keys.
      if (at?.closest('input, textarea, [contenteditable], [role="radiogroup"], [role="tablist"]')) return
      const key = e.key.toLowerCase()
      if (!groupOf(key)) return
      setPicked((was) => withPick(was, key))
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return { ...picked, pick: (v: string) => setPicked((was) => withPick(was, v)) }
}

export function LabBar(lab: ReturnType<typeof useLab>) {
  return (
    <div className={s.bar} role="group" aria-label="Directions for the phone app’s heading, the review and the nav (prototype)">
      {KEYS.map((k, i) => (
        <span key={k} className={s.group}>
          {i > 0 && <span className={s.rule} aria-hidden="true" />}
          <span className={s.name}>{GROUPS[k].name}</span>
          {GROUPS[k].options.map((d) => (
            <button
              key={d.id}
              type="button"
              className={s.option}
              aria-pressed={d.id === lab[k]}
              title={d.note}
              onClick={() => lab.pick(d.id)}
            >
              <kbd>{d.id.toUpperCase()}</kbd>
              <span>{d.name}</span>
            </button>
          ))}
        </span>
      ))}
    </div>
  )
}
