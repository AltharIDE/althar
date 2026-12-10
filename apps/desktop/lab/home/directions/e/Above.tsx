import { Fragment, useEffect, useState } from 'react'

import { HalftoneMark, Icon, type IconName, Light, Logo, ProjectMark } from '@althar/ui/foundations'
import type { ProjectRef } from '@althar/ui/home'
import { LiveDot } from '@althar/ui/primitives'

import { KEEP_DAYS } from '../chats/engine'
import s from './Above.module.css'
import { BigMark, type BigMarkKind } from './BigMark'
import { PrintedWords } from './PrintedWords'

/*
 * What stands over E's composer, one idea each: nothing; a greeting; Althar's mark; the mark printed as the launch
 * sets it, coming up dot by dot in its breathing halo; the mark and the greeting on one line; or what Althar could be
 * asked, changing every few seconds and offered to the composer as its suggestion, for Tab to take; or the mark whose
 * cobalt point breathes while agents are at work, and says how many.
 *
 * Then the second set: where it goes, as places to press (the composer's picker follows); starters, the familiar row of
 * asks to begin from; a sentence saying where work stands, the projects' marks in it; the greeting printed in dots,
 * its full stop the mark's cobalt point; the mark sending out rings of dots, slowly; and Althar's light rising from
 * behind the composer, as from a horizon, in place of the light at the foot.
 */

export type AboveKind =
  | 'none'
  | 'greeting'
  | 'mark'
  | 'printed'
  | 'hello'
  | 'examples'
  | 'pulse'
  | 'where'
  | 'starters'
  | 'sentence'
  | 'words'
  | 'ripple'
  | 'horizon'
  | BigMarkKind

/** A project as the home has it now: how many of its tasks are at work. */
export interface Place {
  readonly project: ProjectRef
  readonly working: number
}

/** No project: a chat on This Mac. */
export const NONE = 'none'

/** Asks to begin from. */
const STARTERS: ReadonlyArray<{ icon: IconName; label: string; ask: string }> = [
  { icon: 'folder', label: 'Free up space', ask: 'Look around this Mac and see what space we can free up' },
  { icon: 'plug', label: 'What’s on port 6196', ask: 'What’s holding port 6196?' },
  { icon: 'load', label: 'Why is it slow', ask: 'Why is my Mac slow?' },
  { icon: 'image', label: 'Tidy the screenshots', ask: 'Rename the screenshots on my desktop so they sort by date' },
]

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

export function Above({
  kind,
  example,
  working,
  places,
  where,
  onWhere,
  onAsk,
}: {
  kind: AboveKind
  example: (typeof EXAMPLES)[number]
  working: number
  places: readonly Place[]
  where: string
  onWhere: (where: string) => void
  onAsk: (text: string) => void
}) {
  switch (kind) {
    case 'where':
      return (
        <div className={s.places} role="radiogroup" aria-label="Where it goes">
          <button type="button" role="radio" aria-checked={where === NONE} className={s.place} onClick={() => onWhere(NONE)}>
            <span className={s.placeMac}>
              <Icon name="computer" size={18} />
            </span>
            <span className={s.placeName}>No project</span>
            <span className={s.placeNote}>Clears in {KEEP_DAYS} days</span>
          </button>
          {places.map((one) => (
            <button
              key={one.project.seed}
              type="button"
              role="radio"
              aria-checked={where === one.project.seed}
              className={s.place}
              onClick={() => onWhere(one.project.seed)}
            >
              <ProjectMark seed={one.project.seed} ink={one.project.ink} size={34} />
              <span className={s.placeName}>{one.project.name}</span>
              <span className={s.placeNote}>
                {one.working > 0 ? (
                  <>
                    <LiveDot /> {one.working} at work
                  </>
                ) : (
                  'Quiet'
                )}
              </span>
            </button>
          ))}
        </div>
      )
    case 'starters':
      return (
        <div className={s.starters}>
          {STARTERS.map((one) => (
            <button key={one.label} type="button" className={s.starter} onClick={() => onAsk(one.ask)}>
              <Icon name={one.icon} size={14} className={s.starterIcon} />
              {one.label}
            </button>
          ))}
        </div>
      )
    case 'sentence':
      return (
        <p className={s.sentence}>
          {places.map((one, i) => (
            <Fragment key={one.project.seed}>
              {i === 0 ? '' : i === places.length - 1 ? ', and ' : ', '}
              <span className={s.named}>
                <ProjectMark seed={one.project.seed} ink={one.project.ink} size={22} />
                {one.project.name}
              </span>{' '}
              {one.working > 0 ? `has ${one.working} at work` : 'is quiet'}
            </Fragment>
          ))}
          <span className={s.point} aria-hidden="true" />
        </p>
      )
    case 'words':
      return <PrintedWords text={greeting(new Date())} />
    case 'ripple':
      return (
        <div className={s.ripple}>
          <span className={s.ring} aria-hidden="true" />
          <span className={s.ring} aria-hidden="true" />
          <Logo size={40} className={s.mark} />
        </div>
      )
    case 'horizon':
      return (
        <div className={s.horizon} aria-hidden="true">
          <Light height={0.95} />
        </div>
      )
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
    case 'drafted':
    case 'prism':
    case 'contours':
    case 'pressed':
    case 'window':
    case 'facets':
      return <BigMark kind={kind} />
    default:
      return null
  }
}
