import { HoverCard } from '@althar/ui/primitives'
import { Icon } from '@althar/ui/foundations'

import { usePick } from '../state.ts'
import s from './run.module.css'

/*
 * 5 · The Run menu's foot. Today's says two things in two sentences, set apart under a rule. A drops it: the menu is a
 * branch switcher and reads as one. B keeps the one thing a person wouldn't guess, in a line no louder than the rows'
 * own quiet words. C tucks it behind an ⓘ at the end of the field, for whoever wonders.
 */

const SHORT = 'New tasks start from the branch picked here.'
const LONG =
  'Picking a branch here also makes it what new tasks start from and their pull requests go into. Picking a task or a pull request only moves Run.'

/** The foot's words, as each direction has them: none in A and C. */
export const useRunNote = (today: string): string | undefined => {
  const pick = usePick('run')
  return pick === 'a' || pick === 'c' ? undefined : pick === 'b' ? SHORT : today
}

/** Whether B's quieter foot is drawn. */
export const useRunQuiet = (): boolean => usePick('run') === 'b'

/** C's ⓘ, at the field's end. */
export function LabRunInfo() {
  const pick = usePick('run')
  if (pick !== 'c') return null
  return (
    <HoverCard card={LONG} placement="below" align="end" width={260}>
      <button type="button" className={s.info} aria-label="What picking a branch does">
        <Icon name="info" size={13} />
      </button>
    </HoverCard>
  )
}
