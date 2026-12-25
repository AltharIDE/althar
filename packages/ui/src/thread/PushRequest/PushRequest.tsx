import { type Words, words } from '@althar/words'

import { Icon } from '../../foundations/Icon/Icon'
import { PushBlocked, PushState } from '../../foundations/vocabulary'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Rhythm } from '../../lib/dom/rhythm'
import { Button } from '../../primitives/Button/Button'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Problem } from '../../primitives/Problem/Problem'
import s from './PushRequest.module.css'

/*
 * The lead asking the person to push its new commits to the task's pull
 * request, in the thread: the commits that would go up, oldest first, and
 * Push, which pushes them and nothing newer. Nothing goes up until the
 * person presses it. Where the branch changed since the lead asked, it says
 * so, and shows what is on the branch now, or why that can't go up and what
 * would let it, with no Push. Once pushed, asked again, or its
 * pull request closed, it stays as a record, quiet, with no Push.
 */

export type PushRequestText = Words['kit']['thread']['pushRequest']

export const pushRequestText: PushRequestText = words.kit.thread.pushRequest

export interface PushRequestCommit {
  /** Its short id: 4e1c0a2. */
  readonly sha: string
  readonly subject: string
}

export type PushRequestProps = RootProps<
  'article',
  {
    /** Where the commits go, as the person reads it: PR #106, or web#3 in a task of several repositories. */
    where: string
    /** Who asks: the lead's name. Without it, the card doesn't say. */
    by?: string
    /** The commits that would go up, oldest first: the first few, where there are many. */
    commits: ReadonlyArray<PushRequestCommit>
    /** How many would go up in all, where more than are listed. */
    count?: number
    state?: PushState
    /** The branch changed since the lead asked: the commits are what is on it now. */
    moved?: boolean
    /** What is on the branch now can't go up, and why: it says so, with what would let it, and offers no Push. */
    blocked?: PushBlocked
    /** When it was asked, or settled: 2m ago. */
    at?: string
    /** Push what it shows. Without it, no Push. */
    onPush?: () => void
    /** The push is under way. */
    pushing?: boolean
    /** Open the pull request on its host. Without it, its name is plain text. */
    onOpen?: () => void
    text?: Partial<PushRequestText>
  }
>

export function PushRequest({
  where,
  by,
  commits: listed,
  count,
  state = PushState.Open,
  moved = false,
  blocked,
  at,
  onPush,
  pushing = false,
  onOpen,
  className,
  text,
  ...rest
}: PushRequestProps) {
  const t = { ...pushRequestText, ...text }
  const open = state === PushState.Open
  const stopped = open && blocked !== undefined
  const total = stopped ? 0 : Math.max(count ?? listed.length, listed.length)
  const kicker = {
    [PushState.Open]: by === undefined ? t.asked : t.asks(by),
    [PushState.Pushed]: t.pushed,
    [PushState.Replaced]: t.replaced,
    [PushState.Closed]: t.closed,
  }[state]
  return (
    <article className={cx(s.card, !open && s.settled, className)} aria-label={t.label(where)} data-rhythm={Rhythm.Card} {...rest}>
      <div className={s.head}>
        <span className={s.kicker}>
          <Icon name={state === PushState.Pushed ? 'check' : 'up'} size={11} className={s.glyph} />
          <span>
            {kicker} ·{' '}
            {onOpen ? (
              <LinkButton className={s.where} aria-label={t.openLabel(where)} onClick={onOpen}>
                {where}
              </LinkButton>
            ) : (
              <span className={s.where}>{where}</span>
            )}
          </span>
          {at !== undefined && <span className={s.at}>{at}</span>}
        </span>
        {/* "this is what is on it now" only over what is on it: with nothing new, the note under says so alone */}
        {open && moved && !stopped && listed.length > 0 && <p className={s.moved}>{t.moved}</p>}
        {stopped && (
          <Problem size="small" className={s.blocked}>
            {t.blocked[blocked](where)}
          </Problem>
        )}
      </div>
      {listed.length > 0 ? (
        <ol className={s.commits}>
          {listed.map((commit) => (
            <li key={commit.sha} className={s.commit}>
              <code className={s.sha}>{commit.sha}</code>
              <span className={s.subject}>{commit.subject}</span>
            </li>
          ))}
          {total > listed.length && <li className={s.more}>{t.more(total - listed.length)}</li>}
        </ol>
      ) : (
        open && !stopped && <p className={s.note}>{t.nothingNew(where)}</p>
      )}
      {open && total > 0 && onPush ? (
        <div className={s.foot}>
          <Button variant="signal" size="small" busy={pushing} aria-label={t.pushLabel(total, where)} onClick={onPush}>
            {t.push(total)}
          </Button>
        </div>
      ) : state === PushState.Replaced ? (
        <p className={s.note}>{t.replacedNote}</p>
      ) : state === PushState.Closed ? (
        <p className={s.note}>{t.closedNote(where)}</p>
      ) : null}
    </article>
  )
}
