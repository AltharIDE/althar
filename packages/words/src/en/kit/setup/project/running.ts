/* What a project runs (Runnables), and the rest of its General: its pulse and its notes. */

import { formats } from '../../../../formats'

const { number, plural } = formats('en-GB')

/** AddRunnable: the dialog that adds something more to run. */
interface AddRunnableText {
  title: string
  description: string
  way: string
  ways: Record<'type' | 'scripts' | 'ask', string>
  command: string
  commandNote: string
  /** An example command. */
  commandPlaceholder: string
  name: string
  nameNote: string
  namePlaceholder: string
  repository: string
  find: (n: number) => string
  scripts: string
  reading: string
  noScripts: string
  ask: string
  askAbout: string
  cancel: string
  add: (n: number) => string
}

const addRunnable: AddRunnableText = {
  title: 'Add something to run',
  description: 'Althar runs it with no agent: on the project, in a copy of the default branch; on a task, in its worktree.',
  way: 'How to add it',
  ways: { type: 'Type a command', scripts: 'From package.json', ask: 'Ask the coordinator' },
  command: 'Command',
  commandNote: 'Run from the repository’s root, once what it needs is installed.',
  commandPlaceholder: 'bun --filter @althar/ui storybook',
  name: 'Name',
  nameNote: 'Optional. Without one, the command names it.',
  namePlaceholder: 'Storybook',
  repository: 'Repository',
  find: (n) => plural(n, { one: 'Find the script', other: `Find among ${number(n)} scripts` }),
  scripts: 'Scripts in package.json',
  reading: 'Reading the repository’s scripts…',
  noScripts: 'The repository has no package.json scripts that aren’t kept already.',
  ask: 'Ask the coordinator',
  askAbout:
    'The request goes in the coordinator’s composer, unsent, after anything you’ve written there, for you to change or send. It reads the repository and keeps what is worth running by hand.',
  cancel: 'Cancel',
  add: (n) => (n > 1 ? `Add ${number(n)}` : 'Add'),
}

/** EditRunnable: the dialog that changes one. */
interface EditRunnableText {
  title: (label: string) => string
  name: string
  namePlaceholder: string
  command: string
  /** Under its command, who said how it runs. */
  from: Record<'repository' | 'person' | 'coordinator' | 'agent', string>
  own: string
  repository: string
  remove: string
  cancel: string
  save: string
}

const editRunnable: EditRunnableText = {
  title: (label) => `Edit ${label}`,
  name: 'Name',
  namePlaceholder: 'What it is, in a word or two',
  command: 'Command',
  from: {
    repository: 'Worked out from the repository. Changing it keeps yours instead.',
    person: 'Added by you.',
    coordinator: 'Added by the coordinator.',
    agent: 'Kept by an agent.',
  },
  own: 'Its repository’s own way to run, which follows the repository as it changes until you change it here.',
  repository: 'Repository',
  remove: 'Remove',
  cancel: 'Cancel',
  save: 'Save',
}

/** RunnableList: what a project runs, in its order. */
interface RunnableListText {
  default: string
  makeDefault: string
  /** Its grip, to drag it by or move it with the arrow keys. */
  move: (label: string) => string
  moveKeys: string
  edit: (label: string) => string
  remove: (label: string) => string
  /** With nothing in it: what will be here. */
  empty: string
  /** Under it: how something gets here. */
  emptyLine: string
  /** A long list's search. */
  find: (n: number) => string
  /** A long list sorted by who added each. */
  kinds: string
  kind: Record<'all' | 'person' | 'repository' | 'agents', string>
  /** What a long list hides until asked. */
  showAll: (n: number) => string
  showFewer: string
  /** Nothing found. */
  noneFound: string
  clear: string
}

const runnableList: RunnableListText = {
  default: 'Default',
  makeDefault: 'Make default',
  move: (label) => `Drag to move ${label}`,
  moveKeys: '↑ ↓',
  edit: (label) => `Edit ${label}`,
  remove: (label) => `Remove ${label}`,
  empty: 'Nothing to run yet',
  emptyLine: 'Add a command you start by hand, such as a dev server or the tests, and Run starts it without an agent.',
  find: (n) => `Find among ${number(n)}`,
  kinds: 'Who added it',
  kind: { all: 'All', person: 'Yours', repository: 'Repository', agents: 'Agents' },
  showAll: (n) => `Show all ${number(n)}`,
  showFewer: 'Show fewer',
  noneFound: 'Nothing here matches.',
  clear: 'Clear',
}

/** Runnables: the whole list, in a dialog. */
interface RunnablesText extends RunnableListText {
  title: (project: string) => string
  description: string
  add: string
  done: string
}

const runnables: RunnablesText = {
  ...runnableList,
  title: (project) => `What ${project} runs`,
  description: 'Drag them into the order you want. The first is the default: a single press of Run runs it.',
  add: 'Add something to run',
  done: 'Done',
}

/** ProjectNotes: the decisions the coordinator kept for a project. */
interface ProjectNotesText {
  /** With none kept yet: what will be here. */
  none: string
  /** Under it: how one gets here. */
  noneLine: string
  /** The pencil that changes one, by what it says. */
  edit: (note: string) => string
  /** The × that takes one out, by what it says. */
  remove: (note: string) => string
  /** The field a note is changed in. */
  field: string
  save: string
  cancel: string
  /** Close to how long a note may be: how many characters are left. */
  left: (n: number) => string
}

const projectNotes: ProjectNotesText = {
  none: 'No notes yet',
  noneLine: 'When you decide something with the coordinator that the code doesn’t show, it keeps a note of it here.',
  edit: (note) => `Edit “${note}”`,
  remove: (note) => `Remove “${note}”`,
  field: 'Note',
  save: 'Save',
  cancel: 'Cancel',
  left: (n) => plural(n, { one: '1 character left', other: `${number(n)} characters left` }),
}

/** ProjectPulse: the head of a project's General, its name, its ink and half a year of its merged work. Dates come written. */
interface ProjectPulseText {
  name: string
  /** Enter pressed with the name cleared. */
  empty: string
  colour: string
  before: string
  after: string
  surprise: string
  /** What merged in the grid's weeks, and since when: 48 merged since Jun. */
  merged: (count: number, since: string) => string
  /** A day pointed at: Fri 30 Oct · 8 merged. */
  day: (date: string, merged: number) => string
  /** The busiest day, at rest. */
  busiest: (day: string) => string
  /** The grid as a picture's name: what merged in it, where that is known. */
  chart: (count: number | null, weeks: number) => string
}

const projectPulse: ProjectPulseText = {
  name: 'Name',
  empty: 'Give the project a name.',
  colour: 'Colour',
  before: 'The ink before',
  after: 'The ink after',
  surprise: 'Surprise me',
  merged: (count, since) => `${number(count)} merged since ${since}`,
  day: (date, merged) => `${date} · ${merged === 0 ? 'nothing merged' : `${number(merged)} merged`}`,
  busiest: (day) => `Busiest: ${day}`,
  chart: (count, weeks) =>
    count === null ? `Merged work over ${number(weeks)} weeks` : `${number(count)} merged over ${number(weeks)} weeks`,
}

export const running = { addRunnable, editRunnable, runnableList, runnables, projectNotes, projectPulse }
