/* @althar/ui/composer. */

import { formats } from '../../formats'

const { number, plural, list } = formats('en-GB')

/** Composer: the one composer, for the project conversation and for a task. */
interface ComposerText {
  send: string
  /** The key that takes a suggestion into the field, shown where the send button would be. */
  takeKey: string
  /** The key that sends or queues, shown in the button's tooltip. */
  sendKey: string
  /** Sending while the agent works: it waits until the agent is done with what it is doing. */
  queue: string
  /** Stops the agent's turn; the task keeps going, and the agent waits for you. */
  stop: string
  /** The host's shortcut for stopping, shown in the button's tooltip. */
  stopKey: string
  /** Sends while the agent works, instead of queueing: it reads it at its next step, or stops at a safe point, and carries on with both. */
  sendNow: string
  /** What Send now does, in its tooltip: the lead takes it in as it goes, where its agent steers, or stops and reads it. */
  sendNowNote: string
  /** What Queue does, in its tooltip, while Enter sends now instead. */
  queueNote: string
  sendNowKey: string
  newlineNote: string
  dictate: string
  /** The microphone while what was said is written down, or the speech model is made ready. */
  dictateBusy: string
  /** The send button while it waits for what was said to be written down, to send it with the rest. */
  finishing: string
  /** Over the field, when sending waited for what was said and it couldn't be written down: nothing went. */
  notSent: string
  /** Takes the not-sent line away. */
  dismissNotSent: string
  /** The microphone while the speech model downloads. */
  dictateProgress: (percent: number) => string
  stopDictating: (elapsed: string) => string
  /** The button beside the microphone that opens the list of microphones. */
  chooseInput: string
  /** The list's name and heading. */
  inputs: string
  /** The first choice: whichever microphone the system uses. */
  systemDefault: string
  /** Under the list, while the system names no microphones. */
  inputsNote: string
  /** The field's placeholder while dictating. */
  listening: string
  /** Over the field, when what was said was written down while you were away. */
  dictatedAway: string
  queued: (n: number) => string
  /** Takes a queued message back into the field. */
  editQueued: string
  /** Sends a queued message now, interrupting the agent with it, rather than when the agent is done. */
  sendQueuedNow: string
  unqueue: (text: string) => string
  /** The button that picks files, images among them, from the computer. */
  addFiles: string
  /** Over the composer while files are held over it. */
  dropFiles: string
  /** The images, files and folders waiting to go, as a list. */
  attachments: (n: number) => string
  removeImage: (name: string) => string
  /** Opens an image large, to mark it up. */
  markUp: (name: string) => string
  readingImage: (name: string) => string
  /** The list of commands' name, while a slash starts what is written. */
  commands: string
}

/** `keys` are the system's chords for stopping the agent and for sending now, as they are drawn. */
const composerBox = (keys: { stop: string; sendNow: string }): ComposerText => ({
  send: 'Send',
  takeKey: 'Tab',
  sendKey: '↵',
  queue: 'Queue',
  stop: 'Interrupt the lead',
  stopKey: keys.stop,
  sendNow: 'Send now',
  sendNowNote: 'The lead reads it at its next step',
  queueNote: 'Waits for the lead to finish',
  sendNowKey: keys.sendNow,
  newlineNote: 'Shift+Enter for a new line',
  dictate: 'Dictate',
  dictateBusy: 'Writing down what you said',
  finishing: 'Finishing the transcription',
  notSent: 'Not sent. The voice note couldn’t be written down.',
  dismissNotSent: 'Dismiss',
  dictateProgress: (percent) => `Dictate, downloading ${number(percent)}%`,
  stopDictating: (elapsed) => `Stop dictating, ${elapsed}`,
  chooseInput: 'Choose the microphone',
  inputs: 'Microphone',
  systemDefault: 'System default',
  inputsNote: 'Others show once the microphone is allowed',
  listening: 'Listening…',
  dictatedAway: 'Written down while you were away',
  queued: (n) => plural(n, { one: 'Queued', other: `${number(n)} queued` }),
  editQueued: 'Edit',
  sendQueuedNow: 'Send now',
  unqueue: (text) => `Take “${text}” out of the queue`,
  addFiles: 'Add files',
  dropFiles: 'Drop to add to your message',
  attachments: (n) => plural(n, { one: '1 attachment to send', other: `${number(n)} attachments to send` }),
  removeImage: (name) => `Remove ${name}`,
  markUp: (name) => `Mark up ${name}`,
  readingImage: (name) => `Reading ${name}`,
  commands: 'Commands',
})

/** CommentChip and CommentCard: a comment waiting in the composer. */
interface CommentChipText {
  /** The chip's own name, which opens the comment again. */
  open: (n: number, note: string) => string
  remove: (n: number) => string
  /** A fact of what it is on that is text quoted from there, on its card. */
  quoted: (value: string) => string
}

const commentChip: CommentChipText = {
  open: (n, note) => `Comment ${number(n)}: ${note}`,
  remove: (n) => `Remove comment ${number(n)}`,
  quoted: (value) => `“${value}”`,
}

/** ContextRing: how full the model's context is, and its detail. */
interface ContextRingText {
  /** The ring's name. */
  label: (percent: number) => string
  /** The panel's name, for assistive technology. */
  panel: string
  /** The panel's one large figure: the share of the context used. */
  share: (percent: number) => string
  /** Used of total, in thousands of tokens. */
  amount: (used: number, total: number) => string
  /** The action that compacts it. */
  compact: string
  /** While it compacts. */
  compacting: string
  /** The action that clears the chat; it asks first. */
  clear: string
  /** An account's line, as the pointer rests on it: its name, and what ran on it. */
  usageTitle: (account: string, what: string) => string
}

/** A count of thousands of tokens, short: 200k, 1M. */
const thousands = (n: number) => (n >= 1000 ? `${number(n / 1000)}M` : `${number(n)}k`)

const contextRing: ContextRingText = {
  label: (p) => `Context ${number(p)}% used`,
  panel: 'Context',
  share: (p) => `${number(p)}%`,
  amount: (used, total) => `${thousands(used)} of ${thousands(total)} tokens`,
  compact: 'Compact',
  compacting: 'Compacting…',
  clear: 'Clear chat…',
  usageTitle: (account, what) => `${account}: ${what}`,
}

/** DictationPill: dictation the person carries with them, away from the composer it was started in. */
interface DictationPillText {
  open: string
  close: string
  stop: string
  discard: string
  back: string
  keep: string
  retry: string
  writing: string
  /** Before anything is heard. */
  nothing: string
  failed: (said: string) => string
  edit: string
}

const dictationPill: DictationPillText = {
  open: 'Show all of what you said',
  close: 'Make it small',
  stop: 'Stop and write it down',
  discard: 'Throw it away',
  back: 'Back to it',
  keep: 'Keep it for later',
  retry: 'Try again',
  writing: 'Writing it down…',
  nothing: 'Listening…',
  failed: (said) => `${said} not written down`,
  edit: 'What you said',
}

/** DictationTray: what stands between the microphone and dictating. */
interface DictationTrayText {
  /** What the tray is, for assistive technology. */
  label: string
  offer: string
  offerFacts: (size: string) => string
  offerNote: string
  download: string
  notNow: string
  asking: string
  /** Under the wait for the system's question; none where the question says it. */
  askingNote?: string
  downloading: string
  downloadingFacts: (got: string, size: string, left?: string) => string
  /** The bar's name. */
  progress: string
  preparing: string
  cancel: string
  /** Closes the tray while the download carries on; the microphone shows how far it has come. */
  hide: string
  stopped: string
  stoppedNote: (got: string, size: string) => string
  retry: string
  noRoom: string
  noRoomNote: (need: string, free: string) => string
  denied: string
  deniedNote: string
  openPrivacy: string
  noMicrophone: string
  noMicrophoneNote: string
  openSound: string
  failed: string
  failedNote: (said?: string) => string
  discard: string
  close: string
}

/** `computer` is what this computer is called: this Mac. */
const dictationTray = (computer: string): DictationTrayText => ({
  label: 'Dictation',
  offer: `Dictation needs a speech model on ${computer}`,
  offerFacts: (size) => `${size}, downloaded once`,
  offerNote: `Runs on ${computer}`,
  download: 'Download',
  notNow: 'Not now',
  asking: 'Waiting for macOS to allow the microphone',
  downloading: 'Downloading the speech model',
  downloadingFacts: (got, size, left) => `${got} of ${size}${left ? `, ${left}` : ''}`,
  progress: 'Speech model download',
  preparing: 'Getting the speech model ready',
  cancel: 'Cancel',
  hide: 'Hide',
  stopped: 'The download stopped',
  stoppedNote: (got, size) => `At ${got} of ${size}`,
  retry: 'Try again',
  noRoom: 'Not enough space for the speech model',
  noRoomNote: (need, free) => `It needs ${need}; ${free} is free.`,
  denied: 'Althar can’t use the microphone',
  deniedNote: 'Turn on Althar in System Settings › Privacy & Security › Microphone, then press the microphone again.',
  openPrivacy: 'Open System Settings',
  noMicrophone: 'No microphone found',
  noMicrophoneNote: 'Connect one, or choose an input in System Settings › Sound.',
  openSound: 'Open Sound settings',
  failed: 'Couldn’t write that down',
  failedNote: (said) => (said ? `What you said (${said}) is kept.` : 'Nothing was written.'),
  discard: 'Throw it away',
  close: 'Close',
})

/** Running: what the agent left running, as a pill on the composer and its list. */
interface RunningText {
  /** The pill's lead-in, and the list's name. */
  title: string
  /** The pill's lead-in when nothing is left running. */
  ran: string
  /** The pill, with more than one. */
  count: (n: number) => string
  exited: (code: number | null) => string
  /** The pill, after what still runs: how many of the rest exited. */
  someExited: (n: number) => string
  stop: string
  stopLabel: (command: string) => string
  /** Clear one that exited from the list. */
  dismiss: string
  dismissLabel: (command: string) => string
  output: string
  outputLabel: (command: string) => string
  openLabel: (url: string) => string
  /** Where it runs, on a worker: on Linux worker 3f9a2c. */
  on: (where: string) => string
}

const running: RunningText = {
  title: 'Running',
  ran: 'Ran',
  count: (n) => `${number(n)} processes`,
  exited: (code) => (code === null ? 'ended' : `exited ${code}`),
  someExited: (n) => `${number(n)} exited`,
  stop: 'Stop',
  stopLabel: (command) => `Stop ${command}`,
  dismiss: 'Clear',
  dismissLabel: (command) => `Clear ${command}`,
  output: 'Output',
  outputLabel: (command) => `Show the output of ${command}`,
  openLabel: (url) => `Open ${url}`,
  on: (where) => `on ${where}`,
}

/** Behind: what goes on behind a task, as one chip on the composer and its popover. */
interface BehindText {
  /** The popover's name. */
  title: string
  waiting: string
  /** Its wait, while it is held back. */
  held: string
  /** Starts it now, though fewer may work for now. */
  startAnyway: string
  /** Under a task that holds a place only by what it left running: what that is, by name, or how many. */
  keptBy: (names: readonly string[]) => string
  stopKept: string
  stopKeptLabel: (title: string) => string
  front: string
  /** The running part, with more than one. */
  running: (n: number) => string
  /** The running part, with nothing running and more than one failed. */
  failed: (n: number) => string
  /** The running part, with nothing running and one failed: Site tests exited 1. */
  exitedOne: (name: string, code: number | null) => string
  /** What finished well, folded. */
  finished: (n: number) => string
  show: string
  hide: string
  clearFinished: string
  listening: string
  /** The sources' part, with more than one. */
  sources: (n: number) => string
  /** The sources' part as the chip says it to a screen reader: `listening`, then what. */
  listeningTo: (listening: string, sources: string) => string
  /** What one part of the chip says to a screen reader, in a row. */
  inARow: (parts: readonly string[]) => string
  stopListening: string
  stopListeningLabel: (source: string) => string
}

const behind: BehindText = {
  title: 'Behind this task',
  waiting: 'Waiting for a place',
  held: 'Held back',
  startAnyway: 'Start anyway',
  keptBy: (names) => plural(names.length, { one: `${names[0]} left running`, other: `${number(names.length)} left running` }),
  stopKept: 'Stop',
  stopKeptLabel: (title) => `Stop what ${title} left running`,
  front: 'Move to the front of the line',
  running: (n) => `${number(n)} running`,
  failed: (n) => `${number(n)} failed`,
  exitedOne: (name, code) => `${name} ${running.exited(code)}`,
  finished: (n) => `${number(n)} finished`,
  show: 'Show',
  hide: 'Hide what finished',
  clearFinished: 'Clear them',
  listening: 'Listening to',
  sources: (n) => `${number(n)} sources`,
  listeningTo: (listening, sources) => `${listening} ${sources}`,
  inARow: (parts) => list(parts, 'unit'),
  stopListening: 'Stop',
  stopListeningLabel: (source) => `Stop listening to ${source}`,
}

/** ModelBrowser: every model every connected runtime offers, in a dialog. */
interface ModelBrowserText {
  title: string
  search: string
  filters: string
  all: string
  pinned: string
  connected: string
  connect: string
  columns: { model: string; runtime: string; context: string; effort: string }
  /** The list's name, and what a screen reader hears as the search narrows it. */
  count: (n: number) => string
  use: (model: string, inUse: boolean) => string
  defaultEffort: (model: string) => string
  pin: (model: string) => string
  pinTitle: (pinned: boolean) => string
  block: (model: string) => string
  blockTitle: (blocked: boolean) => string
  /** A context window, in thousands of tokens. */
  context: (k: number) => string
  /** A model whose runtime doesn't say its context window. */
  noContext: string
  empty: (query: string) => string
  keys: { escape: string; up: string; down: string; enter: string; pin: string }
  move: string
  choose: string
  pinVerb: string
  foot: string
  /** Offered beside a change that didn't go through. */
  retry: string
}

/** `pinChord` is the system's chord that pins the model you are on, as it is drawn. */
const modelBrowser = (pinChord: string): ModelBrowserText => ({
  title: 'Models',
  search: 'Search models',
  filters: 'Filter models',
  all: 'All models',
  pinned: 'Pinned',
  connected: 'Connected',
  connect: 'Connect a runtime',
  columns: { model: 'Model', runtime: 'Runtime', context: 'Context', effort: 'Default effort' },
  count: (n) => `${number(n)} models`,
  use: (model, inUse) => `Use ${model}${inUse ? ', in use' : ''}`,
  defaultEffort: (model) => `Default effort for ${model}`,
  pin: (model) => `Pin ${model}`,
  pinTitle: (pinned) => (pinned ? 'Unpin' : 'Pin'),
  block: (model) => `Don’t use ${model}`,
  blockTitle: (blocked) => (blocked ? 'Use again' : 'Don’t use'),
  context: thousands,
  noContext: '—',
  empty: (q) => `No model matches “${q}”.`,
  keys: { escape: 'esc', up: '↑', down: '↓', enter: '↵', pin: pinChord },
  move: 'move',
  choose: 'use',
  pinVerb: 'pin',
  foot: 'Pinned models show in every picker',
  retry: 'Try again',
})

/** ModelPick: which model sits behind a conversation, and how hard it thinks. */
interface ModelPickText {
  /** The popover's name. */
  label: (owner: string) => string
  /** The button's name: whose pick it is, then what it shows. */
  current: (owner: string, model: string, effort: string | null) => string
  pinned: string
  effort: string
  /** The effort in use is the model's default. */
  isDefault: (model: string) => string
  /** The effort in use is not the default, which is this. */
  otherDefault: (level: string) => string
  makeDefault: string
  all: string
  /** The row that takes this model off what it was picked for. */
  remove: string
  /** The row that opens everyone on the work, where the pick is one of several: the lead's, of a plan with a review. */
  team: string
  /** Going ahead with a pick that asked first, and not. */
  proceed: string
  cancel: string
}

const modelPick: ModelPickText = {
  label: (owner) => `${owner} model and effort`,
  current: (owner, model, effort) => `${owner}: ${model}${effort ? ` ${effort}` : ''}`,
  pinned: 'Pinned models',
  effort: 'Effort',
  isDefault: (model) => `${model} default`,
  otherDefault: (level) => `default ${level}`,
  makeDefault: 'Make this default',
  all: 'All models',
  remove: 'Remove from this step',
  team: 'Change the team…',
  proceed: 'Switch',
  cancel: 'Cancel',
}

/** PlacePick: where what is asked goes, in the composer's lower row. */
interface PlacePickText {
  /** What the button and its menu are: read before the place it names. */
  label: string
  /** The button's name where it names a place: `label`, then the place. */
  named: (label: string, place: string) => string
  /** No project: a chat on this computer. */
  none: string
  /** What no project means, on the computer it is named by. */
  noneNote: (computer: string) => string
  /** What picking a project means. */
  projectNote: string
}

const placePick: PlacePickText = {
  label: 'Where it goes',
  named: (label, place) => `${label}: ${place}`,
  none: 'No project',
  noneNote: (computer) => `A chat on ${computer}`,
  projectNote: 'To its coordinator',
}

/** MergingPill and MergingBack: what is on its way into a branch. Where each stands is worded as a thread's merge line says it. */
interface MergingPillText {
  /** Before what it is called, where there is no branch to name. */
  merging: string
  /** Before the branch, where it isn't the default. */
  into: string
  /** The name of the pill and its card where there is a branch: `into`, then the branch. */
  intoBranch: (into: string, branch: string) => string
  /** For one not in the line yet. */
  later: string
  /** After the label of one sent back, before why. */
  sentBack: string
  /** After the label of one in conflict, before why: where it stands, as a sentence of its own. */
  stoodAt: (state: string) => string
  /** The line that says why one came back, up to why: its label, then `sentBack` or `stoodAt`. */
  backLine: (label: string, said: string) => string
  /** One of the folded pill's rows, as a screen reader hears it: its label and where it stands. */
  row: (label: string, state: string) => string
  /** The folded pill's name: what it is, then each row. */
  folded: (name: string, rows: readonly string[]) => string
}

const mergingPill: MergingPillText = {
  merging: 'Merging',
  into: 'Merging into',
  intoBranch: (into, branch) => `${into} ${branch}`,
  later: 'Not in line yet',
  sentBack: 'sent back.',
  stoodAt: (state) => `${state.toLowerCase()}.`,
  backLine: (label, said) => `${label} ${said}`,
  row: (label, state) => `${label} ${state.toLowerCase()}`,
  folded: (name, rows) => `${name}: ${list(rows, 'unit')}`,
}

/** Goal: the objective the agent works toward, over the composer. */
interface GoalText {
  /** The section's name, and the word before the objective. */
  label: string
  status: { active: string; paused: string; blocked: string; complete: string; limited: string }
  /** Where it stands while it waits, whatever its status. */
  waiting: string
  /** On the line, where another connection set it, such as a window on another computer. */
  fromAnotherConnection: string
  pause: string
  resume: string
  turns: (used: number, limit: number) => string
  edit: string
  clear: string
  /** The field's label while the objective is edited. */
  objective: string
  cancel: string
  save: string
}

const goal: GoalText = {
  label: 'Goal',
  status: {
    active: 'Active',
    paused: 'Paused',
    blocked: 'Blocked',
    complete: 'Complete',
    limited: 'Limit reached',
  },
  waiting: 'Waiting',
  fromAnotherConnection: 'Set from another connection',
  pause: 'Pause',
  resume: 'Resume',
  turns: (used, limit) => `${number(used)} of ${number(limit)} automatic turns used`,
  edit: 'Edit',
  clear: 'Clear',
  objective: 'Objective',
  cancel: 'Cancel',
  save: 'Save',
}

/** MarkUp: an image large, to mark with pins, boxes and arrows before it is sent. */
interface MarkUpText {
  title: string
  tools: string
  pin: string
  box: string
  arrow: string
  done: string
  cancel: string
  remove: string
  /** The image under the marks, for assistive technology. */
  stage: (name: string, marks: number) => string
  /** A pin's note field, by its number. */
  note: (pin: number) => string
  notePlaceholder: string
  /** A mark as the keyboard reaches it: by its kind and its number among those of its kind. */
  markPin: (n: number) => string
  markBox: (n: number) => string
  markArrow: (n: number) => string
  /** How to mark with the keyboard, said with the image. */
  keys: string
}

const markUp: MarkUpText = {
  title: 'Mark up',
  tools: 'Tool',
  pin: 'Pin',
  box: 'Box',
  arrow: 'Arrow',
  done: 'Done',
  cancel: 'Cancel',
  remove: 'Remove',
  stage: (name, marks) => (marks === 0 ? name : `${name}, ${plural(marks, { one: '1 mark', other: `${number(marks)} marks` })}`),
  note: (pin) => `Note for pin ${number(pin)}`,
  notePlaceholder: 'Add a note',
  markPin: (n) => `Pin ${number(n)}`,
  markBox: (n) => `Box ${number(n)}`,
  markArrow: (n) => `Arrow ${number(n)}`,
  keys: 'Press Enter to place the chosen tool’s mark in the middle. Tab to a mark and press Enter to choose it; arrow keys move it, with Alt they resize it, and Delete removes it.',
}

export const composer = {
  composer: composerBox,
  commentChip,
  contextRing,
  dictationPill,
  dictationTray,
  running,
  behind,
  modelBrowser,
  modelPick,
  placePick,
  mergingPill,
  goal,
  markUp,
}
