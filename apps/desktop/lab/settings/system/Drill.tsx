import { type ReactNode, useEffect, useRef, useState } from 'react'

import { ControlDetail } from '@althar/ui/setup'

import s from './parts.module.css'

/*
 * B · Modules: what a page keeps opens in place, as Computers opens a computer. The page's sections give way to the
 * one opened, under its name and a way back to where it was; nothing opens beside it or over it.
 */

/** What is opened, by an id the page gives it, and the way back. */
export function useDrill() {
  const [at, setAt] = useState<string | null>(null)
  return { at, open: (id: string) => setAt(id), back: () => setAt(null) }
}

export function Drill({
  title,
  back,
  aside,
  onBack,
  children,
}: {
  readonly title: string
  /** Where the way back goes: the page's name. */
  readonly back: string
  readonly aside?: ReactNode
  readonly onBack: () => void
  readonly children: ReactNode
}) {
  const here = useRef<HTMLDivElement>(null)
  // Opened from low on a long page: the page goes back to its top, so what opened is where the eye is.
  useEffect(() => {
    here.current?.closest('[data-section]')?.scrollIntoView({ block: 'start' })
  }, [])
  return (
    <div ref={here} className={s.drill}>
      <ControlDetail title={title} onBack={onBack} text={{ back }} headingLevel={2} {...(aside === undefined ? {} : { aside })}>
        <div className={s.drillBody}>{children}</div>
      </ControlDetail>
    </div>
  )
}
