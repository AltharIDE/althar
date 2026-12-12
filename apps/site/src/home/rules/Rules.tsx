import type { ReactNode } from 'react'

import t from './Rules.module.css'

/*
 * The page under its first screen, drawn as a sheet: a hairline down each
 * side of the measure, and at each section's head a rule across between
 * them, a cross where they meet, and the section's number and name by it.
 */

/** The sections the rules are drawn round, from the first after the hero to the last before the end. */
export function Rules({ children }: { children: ReactNode }) {
  return (
    <div className={t.sheet}>
      <span className={t.sides} aria-hidden="true" />
      {children}
    </div>
  )
}

/** Where one section ends and the next begins: the rule across, its crosses, and the next's number and name. */
export function Join({ n, name }: { n: number; name: string }) {
  return (
    <div className={t.join} aria-hidden="true">
      <span className={t.across} />
      <span className={t.label}>
        <b>{String(n).padStart(2, '0')}</b>
        {name}
      </span>
    </div>
  )
}
