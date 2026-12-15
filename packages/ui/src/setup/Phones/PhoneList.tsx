import { useState } from 'react'

import { words } from '@althar/words'

import { Icon } from '../../foundations/Icon/Icon'
import { Button } from '../../primitives/Button/Button'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { AddTile } from '../ToolTiles/ToolParts'
import s from './PhoneList.module.css'

/*
 * The phones a home has paired, as rows: the name each gave itself pairing,
 * when it paired, and Remove on hover. Removing asks first, then takes the
 * phone off at once: the home no longer accepts its key, and it can't open
 * the home again until it pairs again.
 */

export interface PairedPhone {
  readonly id: string
  readonly name: string
  /** When it paired, in words: "3 Nov", "Today". */
  readonly paired: string
  /** Paired in this window, a moment ago. */
  readonly fresh?: boolean
}

export interface PhoneListProps {
  /** The home, as the window names it. */
  readonly home: string
  readonly phones: ReadonlyArray<PairedPhone>
  /** Takes a phone off; left out, the rows have no Remove. */
  readonly onRemove?: (id: string) => void
  readonly dense?: boolean
}

const said = words.kit.setup.phoneList

/**
 * Where a home has paired no phone yet: a tile to pair one, as Computers offers a worker where it has none, saying what
 * a phone is for.
 */
export function PairPhoneTile({ onClick, text }: { onClick: () => void; text?: { title?: string; line?: string } }) {
  return (
    <div className={s.empty}>
      <AddTile onClick={onClick} className={s.pair}>
        <span className={s.pairWords}>
          <span>{text?.title ?? said.pair}</span>
          <span className={s.pairLine}>{text?.line ?? said.pairLine}</span>
        </span>
      </AddTile>
    </div>
  )
}

/** Asks before a phone is taken off. */
export function RemovePhone({
  home,
  phone,
  onClose,
  onRemove,
}: {
  home: string
  phone: PairedPhone
  onClose: () => void
  onRemove: () => void
}) {
  return (
    <Dialog
      title={said.removeTitle(phone.name)}
      description={said.removeNote(home)}
      onClose={onClose}
      actions={
        <>
          <Button onClick={onClose}>{said.cancel}</Button>
          <Button
            variant="danger"
            onClick={() => {
              onClose()
              onRemove()
            }}
          >
            {said.remove}
          </Button>
        </>
      }
    />
  )
}

export function PhoneList({ home, phones, onRemove, dense = false }: PhoneListProps) {
  const [asking, setAsking] = useState<PairedPhone | null>(null)
  return (
    <>
      <ul className={s.rows} data-dense={dense || undefined}>
        {phones.map((phone) => (
          <li key={phone.id} className={s.row} data-fresh={phone.fresh === true || undefined}>
            <span className={s.share}>
              <Icon name="phone" size={dense ? 13 : 14} className={s.icon} />
              <span className={s.words}>
                <span className={s.name} title={phone.name}>
                  {phone.name}
                </span>
                <span className={s.meta}>{phone.fresh === true ? said.justNow : said.paired(phone.paired)}</span>
              </span>
            </span>
            {onRemove !== undefined && (
              <span className={s.remove}>
                <LinkButton className={s.danger} onClick={() => setAsking(phone)}>
                  {said.remove}
                </LinkButton>
              </span>
            )}
          </li>
        ))}
      </ul>
      {asking !== null && onRemove !== undefined && (
        <RemovePhone home={home} phone={asking} onClose={() => setAsking(null)} onRemove={() => onRemove(asking.id)} />
      )}
    </>
  )
}
