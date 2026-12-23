import type { ReactNode } from 'react'

import { Icon, type IconName } from '../../foundations/Icon/Icon'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import type { AutomationCardText } from './AutomationCard'
import s from './AutomationCard.module.css'

/** An old value, struck through, said as what it was. */
export function Was({ value, t }: { value: string; t: AutomationCardText }) {
  return (
    <s className={s.was}>
      <VisuallyHidden>{t.was} </VisuallyHidden>
      {value}
    </s>
  )
}

/** A row of the card: its mark, its name, who or what, a note, and an action at its end. */
export function Row({ icon, label, who, why, act }: { icon: IconName; label: string; who: ReactNode; why?: ReactNode; act?: ReactNode }) {
  return (
    <li className={s.row}>
      <span className={s.rowIcon}>
        <Icon name={icon} size={13} />
      </span>
      <span className={s.label}>{label}</span>
      <span className={s.who}>{who}</span>
      <span className={s.why}>{why}</span>
      <span className={s.act}>{act}</span>
    </li>
  )
}
