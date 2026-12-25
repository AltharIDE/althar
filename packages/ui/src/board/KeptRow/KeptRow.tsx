import { type Words, words } from '@althar/words'

import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Tooltip } from '../../primitives/HoverCard/HoverCard'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Problem } from '../../primitives/Problem/Problem'
import b from '../Board/Board.module.css'
import { CardTitle } from '../Board/CardTitle'
import s from './KeptRow.module.css'

/*
 * A task kept for later, in one line beside the settled ledger: what it is,
 * and when it was kept. Done sits at its end, a check shown as the row is
 * hovered or has the focus, where it is the person's to settle (a review
 * settles as its draft is posted). Anything else, such as another round, is
 * said to its lead, from its task. What went wrong settling it is said under.
 */

export type KeptRowText = Words['kit']['board']['keptRow']

export const keptRowText: KeptRowText = words.kit.board.keptRow

export type KeptRowProps = RootProps<
  'article',
  {
    title: string
    /** When it was kept, in words: kept 5h ago. */
    at: string
    current?: boolean
    onOpen?: () => void
    /** Settles it; absent where it isn't the person's to settle here. */
    onDone?: () => void
    /** What Done does, on hover: that it stops its page, where it left one running. */
    doneHint?: string
    /** Done under way. */
    busy?: boolean
    /** What went wrong settling it, in words. */
    error?: string
    text?: Partial<KeptRowText>
  }
>

/** One row of what was kept for later. Put it in a BoardList. */
export function KeptRow({ title, at, current, onOpen, onDone, doneHint, busy = false, error, text, className, ...rest }: KeptRowProps) {
  const t = { ...keptRowText, ...text }
  return (
    <article className={cx(b.row, s.row, className)} aria-current={current || undefined} {...rest}>
      <CardTitle className={s.title} onOpen={onOpen}>
        {title}
      </CardTitle>
      <span className={s.at}>{at}</span>
      {onDone && (
        <span className={s.done}>
          <Tooltip label={doneHint === undefined ? t.done : t.named(t.done, doneHint)}>
            <IconButton icon="check" label={t.done} size="small" tooltip={false} busy={busy} onClick={onDone} />
          </Tooltip>
        </span>
      )}
      {error && (
        <Problem size="small" className={s.error}>
          {error}
        </Problem>
      )}
    </article>
  )
}
