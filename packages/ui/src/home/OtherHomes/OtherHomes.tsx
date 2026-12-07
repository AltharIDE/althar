import { Icon, type IconName } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import s from './OtherHomes.module.css'

/*
 * What waits on the person in their other homes, over the home they're on: one
 * quiet line, each home with its glyph, its name and the violet dot with how
 * many calls wait there, pressed to go there. Nothing where nothing waits
 * elsewhere: the home they're on is the page.
 */

/** Another home, as the line names it: what waits on the person there. */
export interface OtherHome {
  id: string
  name: string
  /** computer for this one, home for another computer or a server, cloud for Althar Cloud. */
  icon: IconName
  /** Calls waiting on the person there. */
  yours: number
}

export interface OtherHomesText {
  /** The line's name, said before it. */
  label: string
  /** A home's button, read whole: studio, 2 things need you there. */
  home: (name: string, yours: number) => string
}

export const otherHomesText: OtherHomesText = {
  label: 'In your other homes',
  home: (name, yours) => `${name}, ${yours === 1 ? '1 thing needs you' : `${yours} things need you`} there`,
}

export type OtherHomesProps = RootProps<
  'nav',
  {
    homes: readonly OtherHome[]
    /** A home pressed: the window goes there. */
    onOpen: (id: string) => void
    text?: Partial<OtherHomesText>
  }
>

export function OtherHomes({ homes, onOpen, text, className, ...rest }: OtherHomesProps) {
  const t = { ...otherHomesText, ...text }
  const waiting = homes.filter((home) => home.yours > 0)
  if (waiting.length === 0) return null
  return (
    <nav aria-label={t.label} className={cx(s.line, className)} {...rest}>
      <span className={s.label} aria-hidden="true">
        {t.label}
      </span>
      <ul className={s.homes}>
        {waiting.map((home) => (
          <li key={home.id}>
            <button
              type="button"
              className={s.home}
              aria-label={t.home(home.name, home.yours)}
              title={home.name}
              onClick={() => onOpen(home.id)}
            >
              <Icon name={home.icon} size={13} className={s.glyph} />
              <span className={s.name}>{home.name}</span>
              <span className={s.dot} aria-hidden="true" />
              <span className={s.count} aria-hidden="true">
                {home.yours}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </nav>
  )
}
