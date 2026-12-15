/* @althar/ui/thread: the conversation itself. */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** What you said: its bubble, what you sent with it, and where it stands with the agent. */
interface YouText {
  you: string
  youQueued: string
  queued: string
  /** Sent now, while the agent works: until it has stopped at a safe point to read it. */
  interrupting: string
  /** No agent is on its way to read it. */
  notSent: string
  sendAgain: string
  /** Its turn failed, and it waits for you: nothing else sends it. */
  held: string
  tryAgain: string
  view: (name: string) => string
  open: (name: string) => string
  showPaste: (name: string) => string
  undo: string
}

const you: YouText = {
  you: 'You',
  youQueued: 'You, queued',
  queued: 'Queued',
  interrupting: 'Sent now',
  notSent: 'Not sent',
  sendAgain: 'Send again',
  held: 'Waiting for you',
  tryAgain: 'Try again',
  view: (name) => `View ${name}`,
  open: (name) => `Open ${name}`,
  showPaste: (name) => `Show pasted text, ${name}`,
  undo: 'Undo from here',
}

/** The pill over a conversation, and the search over every conversation it opens. */
interface AsidePillText {
  label: string
  coordinator: string
  newAside: string
  add: string
  search: string
  noneFound: (words: string) => string
  older: (count: number) => string
  clearOlder: (count: number) => string
  /** The ×'s name, for the aside it clears. */
  clearOne: (title: string) => string
  /** How many asides the count on the pill stands for. */
  count: (count: number) => string
}

const asidePill: AsidePillText = {
  label: 'Conversations',
  coordinator: 'Coordinator',
  newAside: 'New aside',
  add: 'New aside',
  search: 'Search conversations',
  noneFound: (words) => `No conversation says “${words}”`,
  older: (count) => `${number(count)} older`,
  clearOlder: (count) => plural(count, { one: 'Clear it', other: `Clear these ${number(count)}` }),
  clearOne: (title) => `Clear ${title}`,
  count: (count) => plural(count, { one: '1 aside', other: `${number(count)} asides` }),
}

/** An open aside's move to the board, over its composer. */
interface AsideMovesText {
  makeTask: string
}

const asideMoves: AsideMovesText = {
  makeTask: 'Make it a task',
}

/** The actions under an agent's turn. */
interface TurnText {
  quote: string
  /** Words of Copy's own, where they differ; none by default. */
  copy?: { copy?: string; copied?: string; failed?: string }
}

const turn: TurnText = { quote: 'Quote' }

/** What the coordinator passed on to a task's lead. */
interface RelayedText {
  /** Who passed it on, over it. */
  from: string
  showAll: string
  showLess: string
}

const relayed: RelayedText = { from: 'From the coordinator', showAll: 'Show all', showLess: 'Show less' }

/** A line of Althar's own in a task's thread. */
interface AltharLineText {
  /** Who says it. */
  name: string
  /** The fold that holds the logs of the failed checks it names. */
  logs: string
}

const altharLine: AltharLineText = { name: 'Althar', logs: 'Logs' }

/** The sub-agents an agent split its turn into. */
interface SubAgentsText {
  label: string
  /** Each sub-agent's state, read after its name. */
  state: Record<'running' | 'done' | 'failed' | 'declined' | 'cancelled', string>
}

const subAgents: SubAgentsText = {
  label: 'Sub-agents',
  state: {
    running: 'running',
    done: 'done',
    failed: 'failed',
    declined: 'declined',
    cancelled: 'cancelled',
  },
}

/** The fold under a line of the thread that holds what it is built on. */
interface NoteDetailsText {
  label: string
}

const noteDetails: NoteDetailsText = { label: 'Details' }

/** The dialog that clears the coordinator's chat. */
interface ClearChatText {
  title: string
  /** What choosing to clear the view does, under the title. */
  aboutView: string
  /** What choosing to forget does. */
  aboutForget: string
  /** What is chosen. */
  choice: string
  view: string
  viewNote: string
  /** The view has nothing in it to clear. */
  viewClear: string
  forget: string
  forgetNote: string
  cancel: string
  clearView: string
  clearForget: string
}

const clearChat: ClearChatText = {
  title: 'Clear chat',
  aboutView: 'Only the view is cleared. The coordinator keeps the conversation.',
  aboutForget: 'The coordinator forgets this conversation. Its notes, tasks and errands stay.',
  choice: 'What goes',
  view: 'Clear only the view',
  viewNote: 'The conversation stays here, a press away.',
  viewClear: 'The view is already clear.',
  forget: 'Forget the conversation too',
  forgetNote: 'Can’t be undone.',
  cancel: 'Cancel',
  clearView: 'Clear the view',
  clearForget: 'Clear and forget',
}

/** Where the thread's cleared view begins. */
interface ClearedLineText {
  cleared: string
  earlier: string
  showEarlier: string
  backToNow: string
  undo: string
}

const clearedLine: ClearedLineText = {
  cleared: 'Cleared',
  earlier: 'Earlier conversation',
  showEarlier: 'Show earlier',
  backToNow: 'Back to now',
  undo: 'Undo',
}

/** The dialog that undoes from one of your messages. */
interface UndoTurnText {
  title: string
  description: string
  draft: string
  whatStays: string
  stays: string
  showFull: string
  showLess: string
  reviewEdits: string
  /** The refusal, with the files it names drawn in the sentence. */
  newerEdits: <T>(files: T) => ReadonlyArray<T | string>
  stagedEdits: <T>(files: T) => ReadonlyArray<T | string>
  /** Between the files' names, in that sentence. */
  fileSeparator: string
  keepEdits: string
  unstage: string
  cancel: string
  undo: string
}

const undoTurn: UndoTurnText = {
  title: 'Undo from here?',
  description: 'Restore files and remove this message and later replies.',
  draft: 'The prompt returns to your draft.',
  whatStays: 'What stays',
  stays: 'Other edits, Git history, and actions outside these files. Restored files become local changes.',
  showFull: 'Show full message',
  showLess: 'Show less',
  reviewEdits: 'Review edits',
  newerEdits: (files) => ['Newer edits in ', files, '.'],
  stagedEdits: (files) => ['Staged changes in ', files, '.'],
  fileSeparator: ', ',
  keepEdits: 'Keep or move them before undoing.',
  unstage: 'Unstage them before undoing.',
  cancel: 'Cancel',
  undo: 'Undo from here',
}

/** The ticks beside a long conversation, one for each message. */
interface ThreadNavigatorText {
  label: string
  jump: (position: number, prompt: string) => string
}

const threadNavigator: ThreadNavigatorText = {
  label: 'Conversation navigation',
  jump: (position, prompt) => `Go to message ${number(position)}: ${prompt}`,
}

/** What can be done with words selected in what an agent said. */
interface SelectedWordsText {
  quote: string
  ask: string
}

const selectedWords: SelectedWordsText = { quote: 'Quote', ask: 'Ask in an aside' }

/** Something that arrived from outside: a comment on a pull request, a change to an issue. */
interface ArrivedText {
  /** What happened, when no verb is given. */
  verb: string
  /** The note's name. */
  label: (from: string | undefined, verb: string, where: string) => string
  /** What it says under who wrote it: what they did, and where. */
  line: <T>(verb: T, where: T) => ReadonlyArray<T | string>
}

const arrived: ArrivedText = {
  verb: 'commented on',
  label: (from, verb, where) => `${from ? `${from} ` : ''}${verb} ${where}`,
  line: (verb, where) => [verb, ' ', where],
}

/** A file named in running text. */
interface FileRefText {
  /** The button's name: where is the path and line. */
  open: (where: string) => string
}

const fileRef: FileRefText = { open: (where) => `Open ${where} in the editor` }

/** A numbered citation. */
interface CiteText {
  /** The citation's name. */
  source: (n: number) => string
}

const cite: CiteText = { source: (n) => `Source ${number(n)}` }

/** What the model is thinking, and what it thought. */
interface ReasoningText {
  thinking: string
  thought: (duration: string) => string
  /** Where how long it took isn't known, or was under a second. */
  thoughtBriefly: string
  /** Said once it has taken longer than an answer usually does. */
  slow: string
}

const reasoning: ReasoningText = {
  thinking: 'Thinking',
  thought: (d) => `Thought for ${d}`,
  thoughtBriefly: 'Thought',
  slow: 'longer than usual',
}

/** The header over a turn's work. */
interface WorkedForText {
  took: (duration: string) => string
  /** While the turn runs: how long it has worked so far. */
  working: (duration: string) => string
}

const workedFor: WorkedForText = { took: (d) => `Worked for ${d}`, working: (d) => `Working for ${d}` }

/** The line that stands for a round's work in a task's thread. */
interface WorkLineText {
  /** How long it worked, once it's done. */
  worked: (took: string) => string
  /** How long it has worked so far. */
  working: (took: string) => string
  /** The same, after the name of who worked, for a round that said nothing. */
  workedBy: (took: string) => string
  workingBy: (took: string) => string
}

const workLine: WorkLineText = {
  worked: (took) => `Worked ${took}`,
  working: (took) => `Working · ${took}`,
  workedBy: (took) => `worked ${took}`,
  workingBy: (took) => `working · ${took}`,
}

/** The pictures the lead looked at as it worked. */
interface WorkShotsText {
  view: (name: string) => string
}

const workShots: WorkShotsText = { view: (name) => `View ${name} full size` }

/** Auto moving a task's lead to a lighter model, in its thread. */
interface ModelMoveText {
  moved: (to: string, percent: number, plan: string, window: string, until: string) => string
  keep: (from: string) => string
  back: (from: string) => string
  undo: string
}

const modelMove: ModelMoveText = {
  moved: (to) => `Moved to ${to}.`,
  keep: (from) => `Keep ${from}`,
  back: (from) => `${from} from the next turn.`,
  undo: 'Undo',
}

/** Failed checks' logs, under the note that says they failed. */
interface FailedLogsText {
  /** Why a check's log couldn't be read: its host's refusal, in plain words. */
  missing: (why: string) => string
  /** The way to the check's own page, where its log can't be read here. */
  open: string
}

const failedLogs: FailedLogsText = {
  missing: (why) => `Couldn’t read its log: ${why}.`,
  open: 'Open its page',
}

/** What opens beside the thread. */
interface WorkbenchText {
  /** Its edge's name. */
  width: string
}

const workbench: WorkbenchText = { width: 'Width of the panel' }

/** Where you interrupted the agent's turn. */
interface InterruptedText {
  interrupted: string
}

const interrupted: InterruptedText = { interrupted: 'Interrupted by you' }

/** Where the agent compacted its context. */
interface CompactedText {
  summary: string
  hide: string
}

const compacted: CompactedText = { summary: 'Show summary', hide: 'Hide summary' }

/** Where Althar restarted while the task ran. */
interface RestartedText {
  checking: string
  carriedOn: string
}

const restarted: RestartedText = {
  checking: 'Restarted; checking where the lead got to',
  carriedOn: 'Carried on after a restart',
}

/** A usage limit the project's rule handled. */
interface LimitMovedText {
  movedTo: (what: string) => string
  movedWhy: (runtime: string, resets: string, project: string) => string
  waits: (what: string, resets: string) => string
  waitsWhy: (runtime: string) => string
}

const limitMoved: LimitMovedText = {
  movedTo: (what) => `${what} moved to`,
  movedWhy: (runtime, resets, project) => `${runtime} hit its usage limit, resets ${resets} · by ${project}’s rule`,
  waits: (what, resets) => `${what} waits until ${resets}`,
  waitsWhy: (runtime) => `${runtime} hit its usage limit and no other agent is free`,
}

/** Who leads a task, and a change of it, in its thread. */
interface ModelLineText {
  changedTo: string
  lead: string
  recommended: string
}

const modelLine: ModelLineText = {
  changedTo: 'Lead changed to',
  lead: 'Lead',
  recommended: 'recommended by the coordinator',
}

/** The pill that takes you down to what arrived below. */
interface JumpToLatestText {
  new: (n: number) => string
  /** Without a count. */
  latest: string
  /** After the count, for a screen reader: where the button goes. */
  goes: string
}

const jumpToLatest: JumpToLatestText = { new: (n) => `${number(n)} new`, latest: 'Latest', goes: 'jump to the latest' }

export const conversation = {
  you,
  asidePill,
  asideMoves,
  turn,
  relayed,
  altharLine,
  subAgents,
  noteDetails,
  clearChat,
  clearedLine,
  undoTurn,
  threadNavigator,
  selectedWords,
  arrived,
  fileRef,
  cite,
  reasoning,
  workedFor,
  workLine,
  workShots,
  modelMove,
  failedLogs,
  workbench,
  interrupted,
  compacted,
  restarted,
  limitMoved,
  modelLine,
  jumpToLatest,
}
