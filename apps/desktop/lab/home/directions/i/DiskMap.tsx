import { useEffect, useRef, useState } from 'react'

import type { ThreadItem } from '@althar/contracts'
import { Button, LiveDot } from '@althar/ui/primitives'

import s from './Instruments.module.css'

/*
 * The disk, as the chat finds it out: a ring of what holds the room, drawn as the agent's commands come back. df gives
 * used and free; du splits the used into its folders and Library into what's in it; the search for old node_modules
 * and Althar's worktrees split theirs. Once the agent answers, what can go is cobalt: solid where nothing is lost,
 * striped where it's your call; tick what goes and press Clear, which says yes in the chat. As each removal comes
 * back its slice closes and the free room opens.
 */

interface Leaf {
  readonly id: string
  readonly group: string
  readonly name?: string
  readonly gb: number
  /** What can go: safe loses nothing; maybe is the person's call. */
  readonly can?: 'safe' | 'maybe'
  readonly note?: string
  /** The command whose answer shows it. */
  readonly after?: 'du' | 'find' | 'trees'
  /** The command whose answer clears it. */
  readonly clears?: string
}

const SIZE = 926
const FREE = 55

const LEAVES: ReadonlyArray<Leaf> = [
  { id: 'system', group: 'System', gb: 42 },
  { id: 'apps', group: 'Applications', gb: 68 },
  {
    id: 'derived',
    group: 'Library',
    name: 'Xcode’s DerivedData',
    gb: 41,
    can: 'safe',
    note: 'Xcode builds it again',
    after: 'du',
    clears: 'rm -rf ~/Library/Developer/Xcode/DerivedData',
  },
  {
    id: 'sims',
    group: 'Library',
    name: 'Simulators no Xcode uses',
    gb: 22,
    can: 'safe',
    note: 'Unavailable runtimes only',
    after: 'du',
    clears: 'xcrun simctl delete unavailable',
  },
  { id: 'docker', group: 'Library', name: 'Docker’s disk', gb: 18, can: 'maybe', note: 'Its volumes go with it', after: 'du' },
  { id: 'lib', group: 'Library', name: 'The rest of Library', gb: 157, after: 'du' },
  {
    id: 'modules',
    group: 'Projects',
    name: 'node_modules untouched for 60 days',
    gb: 9,
    can: 'maybe',
    note: 'An install brings them back',
    after: 'find',
  },
  { id: 'repos', group: 'Projects', name: 'Repositories', gb: 115, after: 'find' },
  {
    id: 'trees',
    group: 'Althar’s worktrees',
    name: 'Worktrees of 31 settled tasks',
    gb: 12,
    can: 'safe',
    note: 'Their branches stay',
    after: 'trees',
    clears: 'althar worktrees --settled --remove',
  },
  { id: 'active', group: 'Althar’s worktrees', name: 'Worktrees at work', gb: 84, after: 'trees' },
  { id: 'pictures', group: 'Pictures and Movies', gb: 210 },
  { id: 'other', group: 'Everything else', gb: 93 },
]
const GROUPS = [...new Set(LEAVES.map((leaf) => leaf.group))]
/** A folder's name where it's written on its slice. */
const SHORT: Record<string, string> = { 'Pictures and Movies': 'Pictures', 'Althar’s worktrees': 'Worktrees', 'Everything else': 'Other' }
/** Each folder's ink, darkest first: ink on paper, stepping toward the page. */
const tone = (i: number) => `color-mix(in srgb, var(--t-1) ${64 - i * 7}%, var(--n-2))`

const done = (items: ReadonlyArray<ThreadItem>, start: string) =>
  items.some((item) => item.kind === 'tool_call' && item.content.status === 'completed' && (item.content.command ?? '').startsWith(start))

/** Eases what it's given toward where it's going, on each change; with motion reduced it's there at once. */
const useEased = (target: Readonly<Record<string, number>>) => {
  const [shown, setShown] = useState(target)
  const from = useRef(target)
  const key = JSON.stringify(target)
  useEffect(() => {
    // Where it's going, read back from its key, so a new object with the same numbers isn't a change.
    const target = JSON.parse(key) as Record<string, number>
    const start = { ...from.current }
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      from.current = target
      setShown(target)
      return
    }
    const began = performance.now()
    let frame = 0
    const step = (now: number) => {
      const t = Math.min(1, (now - began) / 900)
      const e = 1 - (1 - t) ** 3
      const next = Object.fromEntries(Object.entries(target).map(([id, to]) => [id, (start[id] ?? 0) + (to - (start[id] ?? 0)) * e]))
      from.current = next
      setShown(next)
      if (t < 1) frame = requestAnimationFrame(step)
    }
    frame = requestAnimationFrame(step)
    return () => cancelAnimationFrame(frame)
  }, [key])
  return shown
}

const arc = (r0: number, r1: number, a0: number, a1: number) => {
  if (a1 - a0 < 0.0005) return ''
  const large = a1 - a0 > Math.PI ? 1 : 0
  const p = (r: number, a: number) => `${(Math.cos(a) * r).toFixed(2)} ${(Math.sin(a) * r).toFixed(2)}`
  return `M${p(r1, a0)} A${r1} ${r1} 0 ${large} 1 ${p(r1, a1)} L${p(r0, a1)} A${r0} ${r0} 0 ${large} 0 ${p(r0, a0)} Z`
}

export function DiskMap({ items, onSay }: { items: ReadonlyArray<ThreadItem>; onSay: (text: string) => void }) {
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set(LEAVES.filter((leaf) => leaf.can === 'safe').map((leaf) => leaf.id)))
  const [asked, setAsked] = useState(false)
  const measured = {
    df: done(items, 'df -h /'),
    du: done(items, 'du -sh'),
    find: done(items, 'find ~/Projects'),
    trees: done(items, 'althar worktrees --settled'),
  }
  const answered = items.some((item) => item.kind === 'agent_message' && item.content.text.includes('95% full'))
  const clearing = asked || items.some((item) => item.kind === 'tool_call' && (item.content.command ?? '').startsWith('rm -rf'))
  const cleared = new Set(LEAVES.filter((leaf) => leaf.clears !== undefined && done(items, leaf.clears)).map((leaf) => leaf.id))
  const split = measured.du

  // What each slice holds now: a cleared one nothing, and the room it held is free.
  const sizes = Object.fromEntries(LEAVES.map((leaf) => [leaf.id, cleared.has(leaf.id) ? 0 : leaf.gb]))
  const freed = LEAVES.filter((leaf) => cleared.has(leaf.id)).reduce((sum, leaf) => sum + leaf.gb, 0)
  const shown = useEased({ ...sizes, free: FREE + freed })
  const k = (Math.PI * 2) / SIZE
  const start = -Math.PI / 2

  // The rings: each folder, and within it what's been looked into; then the free room.
  let at = start
  const groups: Array<{ group: string; a0: number; a1: number; i: number }> = []
  const leaves: Array<{ leaf: Leaf; a0: number; a1: number }> = []
  for (const [i, group] of GROUPS.entries()) {
    const g0 = at
    for (const leaf of LEAVES.filter((one) => one.group === group)) {
      const a1 = at + (shown[leaf.id] ?? 0) * k
      leaves.push({ leaf, a0: at, a1 })
      at = a1
    }
    groups.push({ group, a0: g0, a1: at, i })
  }
  const free = { a0: at, a1: at + (shown.free ?? FREE) * k }
  const groupTotal = (group: string) => LEAVES.filter((one) => one.group === group).reduce((sum, leaf) => sum + (sizes[leaf.id] ?? 0), 0)
  const can = LEAVES.filter((leaf) => leaf.can !== undefined)
  const goes = can.filter((leaf) => picked.has(leaf.id)).reduce((sum, leaf) => sum + leaf.gb, 0)

  return (
    <div className={s.disk}>
      <header className={s.stageHead}>
        <span className={s.stageTitle}>Macintosh HD</span>
        <span className={s.stageNote}>{SIZE} GB</span>
      </header>
      <div className={s.diskBody}>
        <svg
          viewBox="-210 -210 420 420"
          className={s.ring}
          role="img"
          aria-label={`${Math.round(shown.free ?? FREE)} GB free of ${SIZE} GB`}
        >
          <defs>
            <pattern id="disk-maybe" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
              <rect width="6" height="6" fill="var(--live-dim)" />
              <rect width="2.4" height="6" fill="var(--live)" opacity="0.7" />
            </pattern>
          </defs>
          <circle r={200} className={s.ringTrack} />
          {measured.df &&
            (split ? (
              groups.map(({ group, a0, a1, i }) => (
                <path key={group} d={arc(92, 146, a0, a1)} style={{ fill: tone(i) }} className={s.slice} />
              ))
            ) : (
              <path d={arc(92, 146, start, free.a0)} style={{ fill: tone(2) }} className={s.slice} />
            ))}
          {leaves
            .filter(({ leaf }) => leaf.after !== undefined && measured[leaf.after])
            .map(({ leaf, a0, a1 }) => {
              const i = GROUPS.indexOf(leaf.group)
              const lit = answered && leaf.can !== undefined
              const fill = !lit ? tone(i + 1) : leaf.can === 'maybe' || !picked.has(leaf.id) ? 'url(#disk-maybe)' : 'var(--live)'
              return <path key={leaf.id} d={arc(150, 198, a0, a1)} style={{ fill }} className={s.slice} data-lit={lit || undefined} />
            })}
          {split &&
            groups
              .filter(({ a0, a1 }) => a1 - a0 > 0.42)
              .map(({ group, a0, a1, i }) => {
                const mid = (a0 + a1) / 2
                return (
                  <text
                    key={`name-${group}`}
                    x={Math.cos(mid) * 119}
                    y={Math.sin(mid) * 119 + 4}
                    className={s.sliceName}
                    data-on-dark={i < 3 || undefined}
                  >
                    {SHORT[group] ?? group}
                  </text>
                )
              })}
          {measured.df && <path d={arc(92, 198, free.a0, free.a1)} className={s.free} />}
          <text y={-6} className={s.freeFigure}>
            {measured.df ? Math.round(shown.free ?? FREE) : '…'}
          </text>
          <text y={22} className={s.freeWords}>
            {measured.df ? 'GB free' : 'Measuring'}
          </text>
        </svg>

        <div className={s.diskSide}>
          {split && (
            <ul className={s.groups} aria-label="On the disk">
              {GROUPS.map((group, i) => (
                <li key={group}>
                  <span className={s.swatch} style={{ background: tone(i) }} />
                  <span className={s.groupName}>{group}</span>
                  <span className={s.gb}>{Math.round(groupTotal(group))} GB</span>
                </li>
              ))}
              <li>
                <span className={s.swatchFree} />
                <span className={s.groupName}>Free</span>
                <span className={s.gb}>{FREE + freed} GB</span>
              </li>
            </ul>
          )}
          {answered && (
            <section className={s.can} aria-label="What can go">
              <h3 className={s.canHead}>What can go</h3>
              <ul>
                {can.map((leaf) => {
                  const gone = cleared.has(leaf.id)
                  return (
                    <li key={leaf.id} data-gone={gone || undefined}>
                      <label className={s.pick}>
                        <input
                          type="checkbox"
                          checked={picked.has(leaf.id)}
                          disabled={clearing}
                          onChange={() =>
                            setPicked((was) => {
                              const next = new Set(was)
                              if (next.has(leaf.id)) next.delete(leaf.id)
                              else next.add(leaf.id)
                              return next
                            })
                          }
                        />
                        <span className={s.canWords}>
                          <span className={s.canName}>{leaf.name}</span>
                          <span className={s.canNote}>{leaf.note}</span>
                        </span>
                      </label>
                      <span className={s.gb}>{gone ? 'Cleared' : `${leaf.gb} GB`}</span>
                    </li>
                  )
                })}
              </ul>
              <div className={s.canActs}>
                {cleared.size === 3 ? (
                  <span className={s.saidDone}>{FREE + freed} GB free now</span>
                ) : clearing ? (
                  <span className={s.saidDone}>
                    <LiveDot /> Clearing
                  </span>
                ) : (
                  <Button
                    variant="signal"
                    size="small"
                    disabled={goes === 0}
                    onClick={() => {
                      setAsked(true)
                      const n = can.filter((leaf) => picked.has(leaf.id)).length
                      onSay(n === 1 ? 'Yes, clear that one' : `Yes, clear those ${['', '', 'two', 'three', 'four', 'five'][n] ?? n}`)
                    }}
                  >
                    Clear {goes} GB
                  </Button>
                )}
              </div>
            </section>
          )}
        </div>
      </div>
    </div>
  )
}
