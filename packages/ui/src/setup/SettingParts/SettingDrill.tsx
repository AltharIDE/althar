import { type ReactNode, useEffect, useRef } from 'react'

import type { HeadingLevel } from '../../primitives/Heading/Heading'
import { ControlDetail } from '../ControlCenter/ControlCenter'
import s from './SettingParts.module.css'

/*
 * What a settings page keeps, opened: the page's sections give way to it, in place, under its name and a round way
 * back, as Computers opens a computer. Nothing opens beside it or over it.
 */

export interface SettingDrillProps {
  title: string
  /** Where the way back goes: the page's name. */
  back: string
  /** A quiet word at the head's end. */
  aside?: ReactNode
  onBack: () => void
  headingLevel?: HeadingLevel
  children: ReactNode
}

/** A thing a page keeps, opened in place of the page. */
export function SettingDrill({ title, back, aside, onBack, headingLevel = 2, children }: SettingDrillProps) {
  const here = useRef<HTMLDivElement>(null)
  // Opened from low on a long page: back to the page's top, so what opened is where the eye is.
  useEffect(() => {
    here.current?.scrollIntoView?.({ block: 'nearest' })
  }, [])
  return (
    <div ref={here} className={s.drill}>
      <ControlDetail title={title} onBack={onBack} text={{ back }} headingLevel={headingLevel} {...(aside === undefined ? {} : { aside })}>
        <div className={s.drillBody}>{children}</div>
      </ControlDetail>
    </div>
  )
}
