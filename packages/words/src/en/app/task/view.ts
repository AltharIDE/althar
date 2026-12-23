/* The task’s screen and its header, what its presses say, and its team (features/task, features/team). */

import { formats } from '../../../formats'

const { list, number, plural } = formats('en-GB')

/** The task’s screen: its header, composer and faces (features/task/TaskView.tsx). */
const view = {
  thread: 'Thread',
  /** Dictation carried once the person leaves the task: whose it is, and putting another thread's here. */
  carriedTo: (task: string) => `To the lead · ${task}`,
  carriedSend: 'Send to the lead',
  carriedTake: 'Move it to this task',
  /** The sentence under a review's header: what its lead can reach. */
  reach: 'What this review’s lead can reach',
  noLead: 'No lead yet',
  lead: 'Lead',
  /** The lead as a command in the composer names it, inside a sentence: Change the lead’s model. */
  leadNoun: 'lead',
  placeholderBusy: 'Add to the queue, or interrupt the lead',
  placeholderBusySteer: 'Steer the lead, or add to the queue',
  /** Whose usage the composer's ring says, under the context. */
  usageHeading: 'This task',
  placeholder: (lead: string) => (lead === '' ? 'Tell the lead something' : `Tell ${lead} something`),
  needsAgent: 'No agent is signed in. Sign one in from Settings.',
  /** Another agent's model, picked: nothing happens until the person says something. */
  handingOver: (to: string, from: string) => `${to} takes over from ${from} when you send.`,
  /** A goal command sent with images, files or comments: it isn't done until they are sent apart. */
  attachmentsWithGoal: 'Send attachments in a message alongside the goal.',
  /** A conflict with its default branch Althar didn't ask its lead to resolve, and why; the button asks it anyway (ADR-030). */
  conflictUnsent: (why: string) => `Conflicts with its default branch. ${why}`,
  resolveNow: 'Resolve now',
  /** Althar couldn't look for a conflict here, whatever its host says, and why; the button looks again, fetching anew. */
  conflictUnchecked: (why: string) => `Couldn’t check for a conflict with its default branch. ${why}`,
  lookAgain: 'Look again',
  keep: (from: string) => `Keep ${from}`,
  /** What the lead is asked when merging its branch here conflicts: in each repository, the branch it merges into and where. */
  resolve: (conflicts: ReadonlyArray<{ readonly name: string | null; readonly branch: string; readonly files: string }>) => {
    const [only] = conflicts
    if (conflicts.length === 1 && only !== undefined && only.name === null)
      return `${only.branch} has moved on, and merging this task's branch into it conflicts in ${only.files}. Bring the branch up to date: merge ${only.branch} into it, settle each conflict so both sides' changes hold, run the checks, and commit the merge. Merge, don't rebase: a branch that was pushed can't be rewritten. Then say it's ready to merge again.`
    const where = conflicts.map((one) => `in ${one.name ?? 'the repository'}, ${one.branch} conflicts in ${one.files}`).join('; ')
    return `The default branches have moved on, and merging this task's branches into them conflicts: ${where}. Bring each branch up to date: merge its default branch into it, settle each conflict so both sides' changes hold, run the checks, and commit the merge. Merge, don't rebase: a branch that was pushed can't be rewritten. Then say it's ready to merge again.`
  },
  working: 'Working',
  waiting: 'Waiting',
  /** A review of someone else's pull request, drafted: the person's to post. */
  drafted: 'Review drafted',
  /** Drafted by the coordinator, its plan not proposed yet: it is off the board until it is. */
  planning: 'Being planned',
  /** A task that isn't a change, its lead done: the person settles it, or keeps it for later. */
  finished: 'Finished',
  kept: 'Kept for later',
  /** Its folder coming back from its branch, and set up again, before its lead goes on (ADR-056). */
  returning: 'Bringing its folder back',
  /** What the composer suggests to a task that finished and isn't a change, in grey: Tab takes it, Enter sends it to its lead. */
  suggest: 'Mark this as done',
  reply: 'Reply',
  fileAll: (count: number) => `File all ${number(count)}`,
  abandoned: 'Abandoned',
  idle: 'Idle',
  faces: { talk: 'Conversation', out: 'Outputs', graph: 'Graph' },
  /** The key that goes back, as the way back in its bar says it. */
  backKey: 'esc',
  dismiss: 'Dismiss',
  tryAgain: 'Try again',
  files: (count: number) => plural(count, { one: '1 file', other: `${number(count)} files` }),
  reviewDiff: 'Review the changes',
}

/** The task's screen itself (TaskScreen.tsx): where back goes, by name. */
const screen = { home: 'Home' }

/** What the task's presses say where one doesn't go through (useTask.ts). */
const useTask = {
  /** A pull request that was to close as the task was abandoned. */
  stillOpen: (name: string, why: string) => `${name} is still open. ${why}`,
  branchKept: (name: string, why: string) => `${name} is closed, but its branch stays on its host. ${why}`,
  /** What File all says of the drafts it left as they changed since the person looked, by their titles, and whether others were filed. */
  changed: (titles: ReadonlyArray<string>, others: boolean) => {
    const listed = list(titles.map((title) => `“${title}”`))
    const rest = others ? '; the rest were' : ''
    return titles.length === 1
      ? `${listed} changed since you looked, so it wasn’t filed${rest}. Look at it again, then file it.`
      : `${listed} changed since you looked, so they weren’t filed${rest}. Look at them again, then file them.`
  },
}

/** Who does a task, changed from its row, its ⋯ and its composer (features/team/Team.tsx). */
const team = {
  /** A row's menu, named apart from the task's own ⋯ in its header. */
  more: 'The team',
  menu: 'The team',
  start: 'Start',
  hold: 'Hold',
  change: 'Change the team…',
  /** Gives up a row's task, asked first: last in its menu, grey until pointed at, as in a task's own ⋯. */
  abandon: 'Abandon',
  /** The team in a line, at the head of a row's menu: Opus 5.5 · High, GPT-6.1 Sol reviews. */
  team: (lead: string, review: string | null) => (review === null ? lead : `${lead}, ${review}`),
  reviews: (name: string) => `${name} reviews`,
  noReview: 'no review',
  /** The board is being read for the task. */
  reading: 'Reading its team…',
  /** Where the board couldn't be read: Save's words, which read it again. */
  again: 'Try again',
  /** The task is no longer available to change. */
  begun: 'This task is no longer available to change.',
  /** A task that has begun: when each change takes effect. */
  nextTurn: 'From its next turn.',
  nextRound: 'From the next round.',
  /** Its review is held for a usage limit, with no reviewer at it: another starts it on saving. */
  heldNow: 'The review is held for a usage limit. Another model starts it now.',
  /** Its review ran, or it merged: the reviewer named reads what it ships next. */
  nextShip: 'It reads what ships next.',
  /** A review added to a change whose work is up already: it starts on saving. */
  readsNow: 'Its review starts now, on the change as it stands.',
  settled: 'It’s settled, so its team stays.',
}

export const screens = { view, screen, useTask, team }
