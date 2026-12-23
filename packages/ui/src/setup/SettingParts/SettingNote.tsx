import type { ReactNode } from 'react'

import s from './SettingParts.module.css'

/*
 * One line about how a section stands, on a panel of its own; violet, with a dot, only where it is the person's to
 * act on.
 */

export interface SettingNoteProps {
  tone?: 'plain' | 'yours'
  children: ReactNode
  /** What the person can do about it, at its end. */
  action?: ReactNode
}

/** A line that says how something stands, or waits on the person. */
export function SettingNote({ tone = 'plain', children, action }: SettingNoteProps) {
  return (
    <div className={s.note} data-tone={tone}>
      {tone === 'yours' && <span className={s.noteDot} aria-hidden="true" />}
      <span className={s.noteWords}>{children}</span>
      {action}
    </div>
  )
}
