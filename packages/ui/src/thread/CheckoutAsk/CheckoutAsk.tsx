import { useState } from 'react'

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

export interface CheckoutAskText {
  kicker: string
  who: string
  /** Its changes not committed, on what branch (null: detached). */
  changes: (repository: string, branch: string | null) => string
  /** In the middle of a step of git's, on what branch (null: detached). */
  midway: (repository: string, step: CheckoutMidway, branch: string | null) => string
  /** On a branch of the person's own, which it goes back to. */
  branch: (repository: string, branch: string) => string
  /** Its untracked files, counted, which hold nothing back. */
  untracked: (untracked: CheckoutUntracked) => string
  wait: string
  /** Waiting for a merge or a rebase under way: nothing is to be committed. */
  waitFinished: string
  worktree: string
  switch: string
  fromBranch: (branch: string) => string
}

/** Folders in a sentence, each as a folder: `dist/ and build/`. */
const folders = (names: readonly string[]) => {
  const shown = names.map((name) => `${name}/`)
  return shown.length <= 1 ? (shown[0] ?? '') : `${shown.slice(0, -1).join(', ')} and ${shown.at(-1)}`
}

const on = (branch: string | null) => (branch === null ? '' : ` on ${branch}`)

export const checkoutAskText: CheckoutAskText = {
  kicker: 'Local',
  who: 'Before it starts',
  changes: (repository, branch) => `${repository} has uncommitted changes${on(branch)}.`,
  midway: (repository, step, branch) => `${repository} is in the middle of a ${step === 'am' ? 'git am' : step}${on(branch)}.`,
  branch: (repository, branch) => `${repository} is on ${branch}, and goes back to it when you settle this task.`,
  untracked: ({ count, folders: most }) =>
    count === 1
      ? '1 untracked file stays as it is.'
      : `${count} untracked files${most.length === 0 ? '' : `, mostly in ${folders(most)},`} stay as they are.`,
  wait: 'Wait until they’re committed',
  waitFinished: 'Wait until it’s finished',
  worktree: 'Start in a worktree',
  switch: 'Check out its branch',
  fromBranch: (branch) => `Start from ${branch}`,
}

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
