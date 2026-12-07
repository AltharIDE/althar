import { BrandMark } from '@althar/ui/foundations'

import type { Comparison, Has } from '../content/compare'
import s from './parts.module.css'

/*
 * The marks the comparison draws: the other tool's (or its first letter where
 * the kit draws none), and whether a tool does a thing.
 */

/** The other tool's mark, or its first letter on a tile where the kit draws none. */
export function RivalMark({ c, size = 18 }: { c: Comparison; size?: number }) {
  if (c.rival.brand) return <BrandMark brand={c.rival.brand} size={size} />
  return (
    <span className={s.initial} style={{ width: size, height: size, fontSize: size }} aria-hidden="true">
      {c.rival.name.slice(0, 1)}
    </span>
  )
}

const HAS_WORD: Record<Has, string> = { yes: 'Yes', part: 'In part', no: 'No' }

/** Whether a tool does a thing: a check, half a disc, or a dash; said in words for someone who can't see it. */
export function HasMark({ has, size = 18 }: { has: Has; size?: number }) {
  return (
    <>
      <svg className={s.has} data-has={has} viewBox="0 0 18 18" width={size} height={size} aria-hidden="true">
        {has === 'yes' && (
          <path d="M4 9.6l3.3 3.3L14 5.6" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
        )}
        {has === 'part' && (
          <>
            <circle cx="9" cy="9" r="5.6" fill="none" stroke="currentColor" strokeWidth="1.6" />
            <path d="M9 3.4a5.6 5.6 0 0 0 0 11.2z" fill="currentColor" />
          </>
        )}
        {has === 'no' && <path d="M5 9h8" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />}
      </svg>
      <span className={s.sr}>{HAS_WORD[has]}: </span>
    </>
  )
}
