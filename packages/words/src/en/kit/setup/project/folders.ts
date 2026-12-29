/* Where tasks' folders go and when they are removed (TaskFolderPlace, TaskFolders), and how one is set up (SetupTimeline). */

import { formats } from '../../../../formats'

const { number, plural } = formats('en-GB')

/** TaskFolderPlace: where new tasks' folders go. */
interface TaskFolderPlaceText {
  title: string
  free: (size: string) => string
  /** Little room left: new tasks' folders may not fit. */
  low: (size: string) => string
  missing: (inUse: string) => string
  unwritable: (inUse: string) => string
  earlier: (count: number, folder: string) => string
  environment: string
  sandboxed: string
  menu: string
  goIn: string
  default: string
  useInstead: (folder: string) => string
  choose: string
  show: string
}

/** `fileManager` is Finder, File Explorer, Files. */
const taskFolderPlace = (fileManager: string): TaskFolderPlaceText => ({
  title: 'Task folders',
  free: (size) => `${size} free`,
  low: (size) => `${size} left`,
  missing: (inUse) => `Not connected · new tasks use ${inUse}`,
  unwritable: (inUse) => `Can’t be written to · new tasks use ${inUse}`,
  earlier: (count, folder) =>
    plural(count, { one: `1 earlier folder still in ${folder}`, other: `${number(count)} earlier folders still in ${folder}` }),
  environment: 'Set by ALTHAR_WORKTREES',
  sandboxed: 'Kept beside Althar’s data in the Flatpak',
  menu: 'Where task folders go',
  goIn: 'New tasks’ folders go in',
  default: 'Default',
  useInstead: (folder) => `Use ${folder} instead`,
  choose: 'Choose another folder…',
  show: `Show in ${fileManager}`,
})

/** The disk's free space, in bytes, as GB, or TB from a thousand: 612 GB, 1.2 GB, 2.1 TB. */
const taskFolderPlaceSize = (bytes: number): string => {
  const gb = bytes / 1024 ** 3
  if (gb >= 1000) return `${(gb / 1024).toFixed(1)} TB`
  return `${gb < 10 ? gb.toFixed(1) : Math.round(gb)} GB`
}

/** A folder's size, in bytes, as GB, or MB under one: 2.3 GB, 14 GB, 640 MB, under 1 MB. */
const taskFoldersSize = (bytes: number): string => {
  const gb = bytes / 1024 ** 3
  if (bytes < 1024 ** 2) return bytes === 0 ? '0 MB' : 'under 1 MB'
  if (gb < 1) return `${Math.round(bytes / 1024 ** 2)} MB`
  return `${gb < 10 ? gb.toFixed(1) : Math.round(gb)} GB`
}

/** TaskFolders: when finished tasks' folders go, and what the disk holds of them. */
interface TaskFoldersText {
  title: string
  waits: Record<'smart' | 'day' | 'week' | 'month' | 'never', { readonly label: string; readonly note: string }>
  canGo: string
  held: string
  cleanUp: string
  /** What Clean up freed, measured after, in bytes. */
  freed: (bytes: number) => string
  /** The folders' sizes are still being worked out. */
  measuring: string
  /** What folders take where some couldn't be measured: what those that could take, in bytes. */
  unknown: (bytes: number) => string
  /** What the legend opens, as a screen reader names it. */
  list: string
  goesHead: string
  heldHead: string
  why: Record<'uncommitted' | 'unpushed' | 'running' | 'opened' | 'unreadable', string>
  /** What Remove says first, of what goes with a held-back folder or what stays. */
  ask: Record<'uncommitted' | 'unpushed' | 'opened' | 'unreadable', (count: number) => string>
  remove: string
  removeAnyway: string
  /** What the question before removing a folder is named, for a screen reader: Remove, and the task's title. */
  removeNamed: (remove: string, title: string) => string
  cancel: string
  /** With no finished task's folder on this computer: what the bar will show, and how one gets there. */
  none: string
}

const taskFolders: TaskFoldersText = {
  title: 'Remove finished tasks’ folders',
  waits: {
    smart: {
      label: 'Smart',
      note: 'As each task finishes, unless something still needs it. Its branch stays, and it comes back when needed.',
    },
    day: { label: 'After a day', note: 'Sooner when space runs low. Their branches stay.' },
    week: { label: 'After a week', note: 'Sooner when space runs low. Their branches stay.' },
    month: { label: 'After a month', note: 'Sooner when space runs low. Their branches stay.' },
    never: { label: 'Only when I clean up', note: 'Their branches stay.' },
  },
  canGo: 'Can go now',
  held: 'Held back',
  cleanUp: 'Clean up',
  freed: (bytes) => `Freed ${taskFoldersSize(bytes)} just now`,
  measuring: 'Measuring…',
  unknown: (bytes) => (bytes === 0 ? 'unknown' : `at least ${taskFoldersSize(bytes)}`),
  list: 'Finished tasks’ folders',
  goesHead: 'Goes with Clean up',
  heldHead: 'Held back',
  why: { uncommitted: 'Not committed', unpushed: 'Never pushed', running: 'Running', opened: 'Opened today', unreadable: 'Can’t be read' },
  ask: {
    uncommitted: (n) => plural(n, { one: '1 changed file goes with it.', other: `${number(n)} changed files go with it.` }),
    unpushed: (n) =>
      plural(n, {
        one: '1 commit in a submodule, pushed nowhere, goes with it.',
        other: `${number(n)} commits in its submodules, pushed nowhere, go with it.`,
      }),
    opened: () => 'If an editor has it open, its files close there.',
    unreadable: () => 'Git can’t say what is in it: whatever is goes with it.',
  },
  remove: 'Remove',
  removeAnyway: 'Remove anyway',
  removeNamed: (remove, title) => `${remove}: ${title}`,
  cancel: 'Cancel',
  none: 'No finished tasks’ folders yet. A task’s joins the bar once the task is finished.',
}

/** A step of a folder's life that has lines. */
type Part = 'copy' | 'commands' | 'teardown'

/** SetupTimeline: a repository's setup, as a task's folder lives it. */
interface SetupTimelineText {
  steps: Record<Part, string>
  lead: string
  add: Record<Part, string>
  none: Record<Part, string>
  count: (part: Part, n: number) => string
  /** An example in each step's empty field: a file, or a command. */
  placeholder: Record<Part, string>
  /** A line's field, as a screen reader names it. */
  field: Record<Part, string>
  change: string
  earlier: (line: string) => string
  drop: { copy: (line: string) => string; run: (line: string) => string }
  byAgent: string
  byPerson: string
  unrecorded: string
  again: string
  /** Asked before it is handed back: every line goes with it, with nothing to undo. */
  sure: string
  clear: string
  keep: string
}

const setupTimeline: SetupTimelineText = {
  steps: {
    copy: 'Copied in from your checkout',
    commands: 'Then it runs, in order',
    teardown: 'As its folder goes',
  },
  lead: 'The lead starts, and the task works',
  add: { copy: 'Add a file', commands: 'Add a command', teardown: 'Add a command' },
  none: { copy: 'Nothing copied', commands: 'Nothing run', teardown: 'Nothing undone' },
  count: (part, n) =>
    part === 'copy'
      ? plural(n, { one: '1 file', other: `${number(n)} files` })
      : plural(n, { one: '1 command', other: `${number(n)} commands` }),
  placeholder: { copy: '.env.local', commands: 'bun install', teardown: 'docker compose down' },
  field: { copy: 'The file', commands: 'The command', teardown: 'The command' },
  change: 'Change it',
  earlier: (line) => `Run ${line} earlier`,
  drop: { copy: (line) => `Copy ${line} no more`, run: (line) => `Run ${line} no more` },
  byAgent: 'Recorded by an agent as it set a task up; yours once you change it',
  byPerson: 'Yours: an agent asks before it changes it',
  unrecorded: 'An agent records one as it first sets a task up',
  again: 'Let an agent record it again',
  sure: 'Clear this setup? The next task’s agent records it again.',
  clear: 'Clear it',
  keep: 'Keep it',
}

export const folders = { taskFolderPlace, taskFolderPlaceSize, taskFolders, taskFoldersSize, setupTimeline }
