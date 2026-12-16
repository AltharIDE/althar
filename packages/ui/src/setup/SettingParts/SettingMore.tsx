import { type ReactNode, useState } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import s from './SettingParts.module.css'

/* What few people ever change, folded at the foot of its section under a quiet line. */

export interface SettingMoreProps {
  label: string
  children: ReactNode
  defaultOpen?: boolean
}

/** What's rarely needed, folded. */
export function SettingMore({ label, children, defaultOpen = false }: SettingMoreProps) {
  const [open, setOpen] = useState(defaultOpen)
  return (
    <div className={s.more} data-open={open || undefined}>
      <button type="button" className={s.moreButton} aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon name="chevron" size={11} className={s.moreChevron} />
        {label}
      </button>
      {open && <div className={s.moreBody}>{children}</div>}
    </div>
  )
}
