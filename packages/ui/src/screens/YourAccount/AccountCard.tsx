import type { ReactNode } from 'react'

import { HalftoneMark } from '../../foundations/HalftoneMark/HalftoneMark'
import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import { PersonPicture } from './PersonPicture'
import s from './YourAccount.module.css'
import { type YourAccountText, yourAccountText } from './yourAccountText'

export interface AccountCardProps {
  /** Who it is: signed in, or signed out of without choosing to. Nobody, and the card offers signing in. */
  person?: { name: string; picture?: string | undefined } | undefined
  /** Under the name: the handle, Signed out, or what is under way. */
  line: ReactNode
  /** Signed out without choosing to: the picture quieter, and the dot of something to do, which `attention` says. */
  faded?: boolean
  attention?: string | undefined
  /** The account's page is open. */
  current: boolean
  onOpen: () => void
  text?: Partial<YourAccountText>
}

/** Who the person is, a card above everything on Settings' side: pressed, the account's page. */
export function AccountCard({ person, line, faded = false, attention, current, onOpen, text }: AccountCardProps) {
  const t = { ...yourAccountText, ...text }
  return (
    <button type="button" className={cx(s.card, current && s.cardOpen)} aria-current={current ? 'page' : undefined} onClick={onOpen}>
      {person === undefined ? (
        <span className={s.cardMark} aria-hidden="true">
          <HalftoneMark size={20} rise={false} />
        </span>
      ) : (
        <PersonPicture name={person.name} picture={person.picture} size={36} faded={faded} />
      )}
      <span className={s.cardWords}>
        <span className={s.cardName}>{person?.name ?? t.signInTitle}</span>
        <span className={s.cardLine}>{line}</span>
      </span>
      {attention === undefined ? (
        <Icon name="chevron" size={12} className={s.cardGo} />
      ) : (
        <>
          <span className={s.cardDot} aria-hidden="true" />
          <VisuallyHidden>{t.alsoAttention(attention)}</VisuallyHidden>
        </>
      )}
    </button>
  )
}
