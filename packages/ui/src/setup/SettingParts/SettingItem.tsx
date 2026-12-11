import type { ReactNode } from 'react'

import { Icon, type IconName } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import s from './SettingParts.module.css'

/*
 * What a settings page keeps, one item a line, on a panel of their own: repositories, what Run starts, commands with
 * a rule. Each is a module, as Computers draws one: a round picture, its name and one fact under it, a quiet word at
 * its end, and what it can do on hover, over that word, so the ends stay in one column. One that opens goes in, to the
 * right (SettingDrill); one that folds opens under itself, flat, never a card in a card.
 */

export interface SettingItemsProps {
  children: ReactNode
  /** What the list holds, for a screen reader. */
  label?: string
  className?: string
}

/** Things a page keeps, one SettingItem each. */
export function SettingItems({ children, label, className }: SettingItemsProps) {
  return (
    <ul className={cx(s.list, className)} aria-label={label}>
      {children}
    </ul>
  )
}

export interface SettingItemProps {
  /** Its picture: an icon of what it is, on a round of ink… */
  icon?: IconName
  /** …or a mark with its own colours, on a round of paper. */
  mark?: ReactNode
  name: ReactNode
  /** One fact under its name. */
  detail?: ReactNode
  /** The fact is code (a command, a path): in mono. */
  mono?: boolean
  /** A quiet word at its end. */
  aside?: ReactNode
  /** What it can do, on hover or focus, over its aside. */
  actions?: ReactNode
  /** A control at its end, always shown. */
  control?: ReactNode
  /** Goes in, to the right, as a module opens. */
  onOpen?: () => void
  /** What it folds open under itself, flat; with onOpen, it folds rather than going in. */
  open?: ReactNode
  opened?: boolean
  /** Just added: lit a moment where it landed. */
  fresh?: boolean
  className?: string
}

/** One thing a page keeps. */
export function SettingItem({
  icon,
  mark,
  name,
  detail,
  mono = false,
  aside,
  actions,
  control,
  onOpen,
  open,
  opened = false,
  fresh = false,
  className,
}: SettingItemProps) {
  const picture = icon !== undefined || mark !== undefined
  const folds = open !== undefined
  const head = (
    <>
      {picture && (
        <span className={s.itemPicture} aria-hidden="true" data-mark={mark !== undefined || undefined}>
          {mark ?? <Icon name={icon!} size={15} />}
        </span>
      )}
      <span className={s.itemWords}>
        <span className={s.itemName}>{name}</span>
        {detail !== undefined && <span className={mono ? s.itemCode : s.itemDetail}>{detail}</span>}
      </span>
      {aside !== undefined && <span className={s.itemAside}>{aside}</span>}
      {onOpen !== undefined && <Icon name={folds ? 'chevronD' : 'chevron'} size={12} className={s.itemChevron} />}
    </>
  )
  return (
    <li
      className={cx(s.item, className)}
      data-opened={(folds && opened) || undefined}
      data-picture={picture || undefined}
      data-actions={actions !== undefined || undefined}
      data-opens={onOpen !== undefined || undefined}
      data-fresh={fresh || undefined}
    >
      {onOpen !== undefined ? (
        <button type="button" className={s.itemHead} onClick={onOpen} {...(folds ? { 'aria-expanded': opened } : {})}>
          {head}
        </button>
      ) : (
        <div className={s.itemHead}>{head}</div>
      )}
      {(actions !== undefined || control !== undefined) && (
        <span className={s.itemEnd}>
          {actions !== undefined && <span className={s.itemActions}>{actions}</span>}
          {control}
        </span>
      )}
      {folds && opened && <div className={s.itemOpen}>{open}</div>}
    </li>
  )
}
