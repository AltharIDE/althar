import type { ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import { Icon } from '../../foundations/Icon/Icon'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Select } from '../../primitives/Select/Select'
import { SettingList, SettingRow } from '../Preferences/Preferences'

/*
 * How plans start and what review does, as rows of the Settings tab: how
 * long a plan waits before it starts on its own, and what a task does when
 * the check of its fixes reopens a finding the lead then settles again (a
 * task is a conversation plus parts: a fix is checked once at most, so there
 * are no rounds to count). Each is a choice from a few, kept at once. A row that
 * isn't at today's value says so, and goes back to it in one click. Nothing
 * here says what is running now: settings are calm.
 */

/** Seconds a proposed plan waits before it starts on its own; 0 starts it at once. */
export type Countdown = 0 | 10 | 25 | 60
/**
 * Review rounds before the task goes on or is left to the person, as it once was: kept with the setting, so a store or a
 * client before the check reads the same, and read by nothing now.
 */
export type ReviewRounds = 1 | 2 | 3 | 5

/**
 * What a task does when its rounds run out with fixes no review has seen: goes on once every finding is settled, or asks the
 * person.
 */
export type RoundsOut = 'settled' | 'ask'

export interface PlansAndReviewsValue {
  countdown: Countdown
  rounds: ReviewRounds
  roundsOut: RoundsOut
}

/** Today's values, which a row goes back to. */
export const plansAndReviewsDefault: PlansAndReviewsValue = { countdown: 25, rounds: 3, roundsOut: 'settled' }

export type PlansAndReviewsText = Words['kit']['setup']['plansAndReviews']

export const plansAndReviewsText: PlansAndReviewsText = words.kit.setup.plansAndReviews

const COUNTDOWNS: readonly Countdown[] = [0, 10, 25, 60]
const ROUNDS_OUT: readonly RoundsOut[] = ['settled', 'ask']

export interface PlansAndReviewsProps {
  value: PlansAndReviewsValue
  /** What changed; the rest stays. */
  onChange: (change: Partial<PlansAndReviewsValue>) => void
  text?: Partial<PlansAndReviewsText>
}

/** The choices for how plans start, how long review goes on and what happens when it runs out. */
export function PlansAndReviews({ value, onChange, text }: PlansAndReviewsProps) {
  const t = { ...plansAndReviewsText, ...text }
  /** A row: its choice at the end, and, away from today's value, the way back to it in its line. */
  const row = <V extends number | string>(
    key: keyof PlansAndReviewsValue,
    title: string,
    note: string,
    choices: readonly V[],
    label: (choice: V) => string,
    picture: { glyph: ReactNode } | { mark: ReactNode },
    width = 150,
  ) => {
    const chosen = value[key] as V
    const today = plansAndReviewsDefault[key] as V
    return (
      <SettingRow
        title={title}
        {...picture}
        note={
          <>
            {note}
            {chosen !== today && (
              <>
                {' '}
                <LinkButton onClick={() => onChange({ [key]: today })}>{t.reset(label(today))}</LinkButton>
              </>
            )}
          </>
        }
      >
        {() => (
          <Select<string>
            label={title}
            value={String(chosen)}
            onChange={(next) => onChange({ [key]: typeof today === 'number' ? Number(next) : next })}
            options={choices.map((choice) => ({ value: String(choice), label: label(choice) }))}
            width={width}
          />
        )}
      </SettingRow>
    )
  }
  return (
    <SettingList>
      {row('countdown', t.countdown.title, t.countdown.note(value.countdown), COUNTDOWNS, t.countdown.label, {
        glyph: <Icon name="clock" size={15} />,
      })}
      {row(
        'roundsOut',
        t.roundsOut.title,
        t.roundsOut.note(value.roundsOut),
        ROUNDS_OUT,
        t.roundsOut.label,
        { glyph: <Icon name="hold" size={15} /> },
        280,
      )}
    </SettingList>
  )
}
