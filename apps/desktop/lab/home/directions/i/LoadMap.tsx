import type { ThreadItem } from '@althar/contracts'
import { Button, LiveDot } from '@althar/ui/primitives'

import s from './Instruments.module.css'

/*
 * What keeps this Mac busy, as the chat finds it out: each process a disc as large as its share of the processors,
 * drawn once top answers. Once the agent names the cause it's ringed in violet, with the one press that deals with
 * it, which says yes in the chat; when top answers again, the discs are this minute's.
 */

interface Process {
  readonly id: string
  readonly name: string
  readonly what: string
  readonly cpu: number
  readonly after: number
  readonly x: number
  readonly y: number
}

const PROCESSES: ReadonlyArray<Process> = [
  { id: 'mds', name: 'mds_stores', what: 'Spotlight, indexing ~/Charrette', cpu: 212, after: 0, x: 180, y: 220 },
  { id: 'node', name: 'node', what: 'Home lab’s dev server', cpu: 148, after: 141, x: 440, y: 170 },
  { id: 'claude', name: 'claude', what: 'Claude Code', cpu: 61, after: 58, x: 420, y: 360 },
  { id: 'window', name: 'WindowServer', what: 'The screen', cpu: 38, after: 32, x: 566, y: 318 },
  { id: 'althar', name: 'Althar Helper', what: 'Althar', cpu: 12, after: 11, x: 290, y: 414 },
]

const done = (items: ReadonlyArray<ThreadItem>, start: string) =>
  items.filter((item) => item.kind === 'tool_call' && item.content.status === 'completed' && (item.content.command ?? '').startsWith(start))
    .length

/** A disc's radius for its share: its area, the processors it takes. */
const radiusOf = (cpu: number) => Math.max(10, Math.sqrt(cpu) * 9.2)

export function LoadMap({ items, onSay }: { items: ReadonlyArray<ThreadItem>; onSay: (text: string) => void }) {
  const looked = done(items, 'top ')
  const answered = items.some((item) => item.kind === 'agent_message' && item.content.text.includes('Spotlight'))
  const asked = items.filter((item) => item.kind === 'user_message').length > 1
  const settled = looked > 1
  const total = PROCESSES.reduce((sum, one) => sum + (settled ? one.after : one.cpu), 0)
  return (
    <div className={s.load}>
      <header className={s.stageHead}>
        <span className={s.stageTitle}>Processors</span>
        <span className={s.stageNote}>{looked === 0 ? 'Measuring' : `${Math.round(total / 16)}% of 16 cores`}</span>
      </header>
      <svg viewBox="0 0 640 460" className={s.bubbles} role="img" aria-label="The busiest processes, by their share of the processors">
        {looked > 0 &&
          PROCESSES.map((one) => {
            const cpu = settled ? one.after : one.cpu
            const r = radiusOf(cpu)
            const cause = answered && one.id === 'mds' && !settled
            return (
              <g key={one.id} transform={`translate(${one.x} ${one.y})`} className={s.bubble} data-cause={cause || undefined}>
                <circle r={r} className={s.disc} data-gone={cpu === 0 || undefined} />
                {cause && <circle r={r + 8} className={s.causeRing} />}
                {cpu > 0 ? (
                  <>
                    <text y={r > 40 ? -4 : -2} className={s.discName} data-small={r < 40 || undefined}>
                      {one.name}
                    </text>
                    <text y={r > 40 ? 16 : 12} className={s.discCpu} data-small={r < 40 || undefined}>
                      {cpu}%
                    </text>
                  </>
                ) : (
                  <text y={4} className={s.discGone}>
                    Spotlight: 0%
                  </text>
                )}
              </g>
            )
          })}
      </svg>
      {answered && (
        <div className={s.cause}>
          <span className={s.causeWords}>
            <span className={s.canName}>Spotlight is indexing ~/Charrette</span>
            <span className={s.canNote}>
              Althar’s 38 worktrees; each task’s install sets it off again. Nothing you search for lives there.
            </span>
          </span>
          {settled ? (
            <span className={s.saidDone}>Left out of Spotlight</span>
          ) : asked ? (
            <span className={s.saidDone}>
              <LiveDot /> Leaving it out
            </span>
          ) : (
            <Button variant="signal" size="small" onClick={() => onSay('Yes, leave it out of Spotlight')}>
              Leave it out of Spotlight
            </Button>
          )}
        </div>
      )}
    </div>
  )
}
