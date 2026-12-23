import { useState } from 'react'

import { type Words, words } from '@althar/words'

import { FileChips } from '../../board/BoardCard/Chips'
import { AskCard, AskFoot } from '../../primitives/Ask/Ask'
import { Button } from '../../primitives/Button/Button'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import s from './CheckoutAsk.module.css'

/*
 * What Althar asks before a Local task takes the person's checkout
 * (ADR-091): it has changes that aren't committed, which nothing switches
 * under, stashes or resets; or it is on a branch of the person's own, which
 * it goes back to once the task is settled. Each way on in a button: wait
 * until the changes are committed, check out the task's branch, start the
 * task from the person's branch, or start it in a worktree instead.
 *
 * Only files git tracks are changes, listed by name. Files it doesn't track
 * never hold a task back (DEV-322): where the checkout has some, a line under
 * the list counts them, by the folders most are in, and says they stay as
 * they are. In the middle of a merge or a rebase, it waits for that to
 * finish, never asking for a commit of what didn't change.
 */

export type CheckoutAnswer = 'wait' | 'worktree' | 'switch' | 'from_branch'

/** A step of git's the checkout is in the middle of: `am`, patches being applied. */
export type CheckoutMidway = 'merge' | 'rebase' | 'cherry-pick' | 'revert' | 'am'

/** The files git doesn't track in the checkout: how many, and the top-level folders most of them are in, the most first. */
export interface CheckoutUntracked {
  count: number
  folders: readonly string[]
}

export type CheckoutAskText = Words['kit']['thread']['checkoutAsk']

export const checkoutAskText: CheckoutAskText = words.kit.thread.checkoutAsk

export interface CheckoutAskProps {
  repository: string
  holdup: 'changes' | 'branch'
  /** For changes not committed: which files git tracks. */
  files?: readonly string[]
  /** For changes: the files git doesn't track there, which stay as they are; none where it has none. */
  untracked?: CheckoutUntracked | undefined
  /** For changes: a step of git's under way, which counts as them. */
  midway?: CheckoutMidway | undefined
  /** The branch the checkout is on; null where it is detached. */
  branch: string | null
  onAnswer: (answer: CheckoutAnswer) => void
  text?: Partial<CheckoutAskText>
  className?: string
}

export function CheckoutAsk({ repository, holdup, files = [], untracked, midway, branch, onAnswer, text, className }: CheckoutAskProps) {
  const t = { ...checkoutAskText, ...text }
  // Answered once: the runtime moves on, and the card goes with the call.
  const [said, setSaid] = useState<CheckoutAnswer | null>(null)
  const answer = (choice: CheckoutAnswer) => {
    if (said !== null) return
    setSaid(choice)
    onAnswer(choice)
  }
  const busy = (choice: CheckoutAnswer) => ({ disabled: said !== null, busy: said === choice })
  const changes = holdup === 'changes'
  const what = !changes
    ? t.branch(repository, branch ?? '')
    : midway === undefined
      ? t.changes(repository, branch)
      : t.midway(repository, midway, branch)
  return (
    <AskCard icon="folder" kicker={t.kicker} who={t.who} what={what} {...(className === undefined ? {} : { className })}>
      {changes && files.length > 0 && <FileChips files={files.map((path) => ({ path }))} />}
      {changes && untracked !== undefined && untracked.count > 0 && <p className={s.untracked}>{t.untracked(untracked)}</p>}
      <AskFoot>
        {changes ? (
          <Button variant="signal" onClick={() => answer('wait')} {...busy('wait')}>
            {midway === undefined ? t.wait : t.waitFinished}
          </Button>
        ) : (
          <Button variant="signal" onClick={() => answer('switch')} {...busy('switch')}>
            {t.switch}
          </Button>
        )}
        <Button onClick={() => answer('worktree')} {...busy('worktree')}>
          {t.worktree}
        </Button>
        {holdup === 'branch' && branch !== null && (
          <LinkButton onClick={() => answer('from_branch')} disabled={said !== null}>
            {t.fromBranch(branch)}
          </LinkButton>
        )}
      </AskFoot>
    </AskCard>
  )
}
