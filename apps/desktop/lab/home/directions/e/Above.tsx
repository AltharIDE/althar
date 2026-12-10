import { useEffect, useState } from 'react'

import { HalftoneMark, Logo } from '@althar/ui/foundations'
import { LiveDot } from '@althar/ui/primitives'

import s from './Above.module.css'

/*
 * What stands over E's composer, one idea each: nothing; a greeting; Althar's mark; the mark printed as the launch
 * sets it, coming up dot by dot in its breathing halo; the mark and the greeting on one line; or what Althar could be
 * asked, changing every few seconds and offered to the composer as its suggestion, for Tab to take; or the mark whose
 * cobalt point breathes while agents are at work, and says how many.
 */

export type AboveKind = 'none' | 'greeting' | 'mark' | 'printed' | 'hello' | 'examples' | 'pulse'

/** The person, as the greeting says them. */
const NAME = 'Balázs'

/** What Althar could be asked here: the end of "Ask Althar to …", and the ask it puts in the composer. */
export const EXAMPLES = [
  { says: 'free up space on this Mac', ask: 'Look around this Mac and see what space we can free up' },
  { says: 'find what’s holding port 6196', ask: 'What’s holding port 6196?' },
  { says: 'work out why this Mac is slow', ask: 'Why is my Mac slow?' },
  { says: 'rename the screenshots by date', ask: 'Rename the screenshots on my desktop so they sort by date' },
] as const

const EVERY = 3200

/** Which example stands now: the next every few seconds, while they're shown. */
export const useExample = (shown: boolean) => {
  const [index, setIndex] = useState(0)
  useEffect(() => {
    if (!shown) return
    const every = window.setInterval(() => setIndex((one) => (one + 1) % EXAMPLES.length), EVERY)
    return () => window.clearInterval(every)
  }, [shown])
  return EXAMPLES[index]!
}

const greeting = (now: Date) => {
  const hour = now.getHours()
  return hour >= 5 && hour < 12 ? 'Good morning' : hour >= 12 && hour < 18 ? 'Good afternoon' : 'Good evening'
}

export function Above({ kind, example, working }: { kind: AboveKind; example: (typeof EXAMPLES)[number]; working: number }) {
  switch (kind) {
    case 'pulse':
      return (
        <div className={s.pulse}>
          <span className={s.live}>
            {working > 0 && <span className={s.glow} aria-hidden="true" />}
            <Logo size={52} className={s.mark} />
          </span>
          <span className={s.working}>
            {working > 0 ? (
              <>
                <LiveDot />
                {working} {working === 1 ? 'task' : 'tasks'} at work
              </>
            ) : (
              'Nothing at work'
            )}
          </span>
        </div>
      )
    case 'greeting':
      return (
        <h1 className={s.greeting}>
          {greeting(new Date())}, {NAME}
        </h1>
      )
    case 'mark':
      return <Logo size={44} className={s.mark} />
    case 'printed':
      return (
        <div className={s.printed}>
          <div className={s.halo} aria-hidden="true" />
          <HalftoneMark size={92} />
        </div>
      )
    case 'hello':
      return (
        <h1 className={s.hello}>
          <Logo size={30} />
          {greeting(new Date())}, {NAME}
        </h1>
      )
    case 'examples':
      return (
        <p className={s.examples} aria-live="off">
          <span className={s.ask}>Ask Althar to</span>{' '}
          <span key={example.says} className={s.example}>
            {example.says}
          </span>
        </p>
      )
    default:
      return null
  }
}
