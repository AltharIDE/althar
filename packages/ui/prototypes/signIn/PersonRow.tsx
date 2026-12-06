import type { ReactNode } from 'react'

import { cx } from '../../src/lib/dom/cx'
import s from './lab.module.css'
import { PERSON } from './signIn'

/** Who is signed in: their initials, name and email; what goes at its end, such as Sign out. */
export function PersonRow({ end, large = false }: { end?: ReactNode; large?: boolean }) {
  return (
    <div className={cx(s.person, large && s.personLarge)}>
      <span className={s.initials} aria-hidden="true">
        {PERSON.initials}
      </span>
      <span className={s.personWords}>
        <span className={s.personName}>{PERSON.name}</span>
        <span className={s.personEmail}>{PERSON.email}</span>
      </span>
      {end !== undefined && <span className={s.personEnd}>{end}</span>}
    </div>
  )
}
