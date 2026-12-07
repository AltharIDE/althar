import type { ReactNode } from 'react'

import { HalftoneMark } from '../../foundations/HalftoneMark/HalftoneMark'
import { PersonPicture } from './PersonPicture'
import s from './YourAccount.module.css'

export interface SignInHeroProps {
  /** Signed out without choosing to: who it was, their picture quieter, so it is plain whose account to sign in to again. */
  person?: { name: string; picture?: string | undefined } | undefined
  title: string
  line: string
  /** Sign in, or the code in its place. */
  children: ReactNode
}

/**
 * The account's page signed out, in the same shape as signed in, so nothing jumps as the person signs in or out: the
 * large circle where their picture will be, with Althar's mark, or theirs as it was; beside it, the way in.
 */
export function SignInHero({ person, title, line, children }: SignInHeroProps) {
  return (
    <div className={s.hero}>
      <span className={s.heroPicture}>
        {person === undefined ? (
          <span className={s.heroMark} aria-hidden="true">
            <HalftoneMark size={34} rise={false} />
          </span>
        ) : (
          <PersonPicture name={person.name} picture={person.picture} size={80} faded />
        )}
      </span>
      <div className={s.heroOffer}>
        <h2 className={s.heroTitle}>{title}</h2>
        <p className={s.heroLine}>{line}</p>
        {children}
      </div>
    </div>
  )
}
