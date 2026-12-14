import { Button } from '../../primitives/Button/Button'
import { Menu, MenuRadioGroup, MenuRadioItem } from '../../primitives/Menu/Menu'
import s from './ChangeView.module.css'

/*
 * What a task's diff is measured from (decisions: desktop-app § A diff since you looked): the whole change, since its
 * base; what changed since the person last looked; or since a round of its lead, each named by what it was asked.
 * It is the "since" of the line that says how much the diff holds, so the line reads as one sentence: "12 lines in 3
 * files since you looked, Tuesday 14:02". A point that couldn't be kept whole isn't offered, and the menu's foot
 * says why.
 */

/** The whole change, since you looked, or a round by its key. */
export const SINCE_BASE = 'base'
export const SINCE_SEEN = 'seen'

/** A round of the task's lead, as the choice offers it. */
export interface ChangeRangeRound {
  /** Its key, as the choice's value. */
  readonly key: string
  /** What it was asked, in the menu: `You: also handle the empty cart`, `Review: 3 findings`. */
  readonly label: string
  /** What it is since, in the line: `since “also handle the empty cart”`. */
  readonly since: string
  /** When it began: `14:02`, `Tuesday 14:02`. */
  readonly when: string
}

export interface ChangeRangeText {
  label: string
  base: string
  baseHint: string
  seen: string
  rounds: string
  /** What each is since, in the line. */
  sinceBase: string
  sinceSeen: string
}

export const changeRangeText: ChangeRangeText = {
  label: 'What changed since',
  base: 'Since the base',
  baseHint: 'The whole change',
  seen: 'Since you looked',
  rounds: 'Since a round',
  sinceBase: 'since the base',
  sinceSeen: 'since you looked',
}

export interface ChangeRangeProps {
  /** `base`, `seen`, or a round's key. */
  value: string
  /** Since you looked, where it is offered: when they looked. */
  seen?: { readonly when: string } | null
  /** The rounds offered, newest first. */
  rounds?: readonly ChangeRangeRound[]
  /** Why a point isn't offered, at the menu's foot. */
  missing?: string | null
  onChange: (value: string) => void
  text?: Partial<ChangeRangeText>
}

/** What the line says the diff is since, for a value. */
export const sinceOf = (value: string, rounds: readonly ChangeRangeRound[], text?: Partial<ChangeRangeText>): string => {
  const t = { ...changeRangeText, ...text }
  if (value === SINCE_SEEN) return t.sinceSeen
  return rounds.find((round) => round.key === value)?.since ?? t.sinceBase
}

/** The choice, as the "since" of the diff's line: a quiet button that opens the points it can be measured from. */
export function ChangeRange({ value, seen = null, rounds = [], missing = null, onChange, text }: ChangeRangeProps) {
  const t = { ...changeRangeText, ...text }
  const since = sinceOf(value, rounds, text)
  return (
    <Menu
      label={t.label}
      width={320}
      {...(missing === null ? {} : { note: missing })}
      trigger={
        <Button variant="quiet" size="small" trailingIcon="chevronD" className={s.since} title={since}>
          <span className={s.sinceWords}>{since}</span>
        </Button>
      }
    >
      <MenuRadioGroup
        label={t.label}
        value={value === SINCE_SEEN ? SINCE_SEEN : value === SINCE_BASE ? SINCE_BASE : ''}
        onChange={onChange}
      >
        <MenuRadioItem value={SINCE_BASE} hint={t.baseHint}>
          {t.base}
        </MenuRadioItem>
        {seen !== null && (
          <MenuRadioItem value={SINCE_SEEN} hint={seen.when}>
            {t.seen}
          </MenuRadioItem>
        )}
      </MenuRadioGroup>
      {rounds.length > 0 && (
        <MenuRadioGroup label={t.rounds} value={rounds.some((round) => round.key === value) ? value : ''} onChange={onChange}>
          {rounds.map((round) => (
            <MenuRadioItem key={round.key} value={round.key} hint={round.when}>
              <span className={s.roundLabel} title={round.label}>
                {round.label}
              </span>
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      )}
    </Menu>
  )
}
