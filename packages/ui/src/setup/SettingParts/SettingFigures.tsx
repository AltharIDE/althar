import type { ReactNode } from 'react'

import s from './SettingParts.module.css'

/* How often something happened, as a few numbers in a line: a tally, never a chart. */

export interface SettingFigure {
  figure: number | string
  name: string
}

export interface SettingFiguresProps {
  items: ReadonlyArray<SettingFigure>
  /** A line under them. */
  foot?: ReactNode
}

/** A few numbers in a line. */
export function SettingFigures({ items, foot }: SettingFiguresProps) {
  return (
    <div className={s.figures}>
      {items.map((one) => (
        <span key={one.name} className={s.figure}>
          <b>{one.figure}</b> {one.name}
        </span>
      ))}
      {foot !== undefined && <span className={s.figuresFoot}>{foot}</span>}
    </div>
  )
}
