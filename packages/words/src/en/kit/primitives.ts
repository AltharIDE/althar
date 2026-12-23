/* @althar/ui/primitives. */

/** Ask: something that waits on a person, once answered. */
interface AskText {
  /** Takes the answer back. */
  undo: string
}

const ask: AskText = { undo: 'Undo' }

/** BranchSelect: a branch, picked from a repository's branches. */
interface BranchSelectText {
  find: string
  /** Beside the default branch in the list. */
  defaultBranch: string
  /** The last row, for a name the list doesn't have: Create release/0.9.0 from main. */
  create: string
  from: (branch: string) => string
  /** In that row's place, for a name git wouldn't take. */
  unnameable: string
  none: (typed: string) => string
  /** The button's accessible name, what the branch is for and the branch: Work toward: release/0.8.0. */
  named: (label: string, branch: string) => string
}

const branchSelect: BranchSelectText = {
  find: 'Find or name a branch',
  defaultBranch: 'default',
  create: 'Create',
  from: (branch) => `from ${branch}`,
  unnameable: 'A branch’s name can’t have spaces, or end in / or .',
  none: (typed) => `No branch called “${typed}”`,
  named: (label, branch) => `${label}: ${branch}`,
}

/** Checks: what a change was checked by. */
interface ChecksText {
  /** Where each check is, read after its name. */
  state: Record<'passed' | 'running' | 'held' | 'queued' | 'failed' | 'skipped', string>
  /** Beside a check a project rule added. */
  added: string
}

const checks: ChecksText = {
  state: {
    passed: 'passed',
    running: 'running',
    held: 'held on your call',
    queued: 'queued',
    failed: 'failed',
    skipped: 'skipped',
  },
  added: 'by rule',
}

/** CopyButton. */
interface CopyButtonText {
  /** The button's name, and its label when not ghost. */
  copy: string
  copied: string
  failed: string
}

const copyButton: CopyButtonText = { copy: 'Copy', copied: 'Copied', failed: 'Couldn’t copy' }

/** Dialog. */
interface DialogText {
  back: string
}

const dialog: DialogText = { back: 'Back' }

/** FileChanges: the files a change touched. */
interface FileChangesText {
  open: (path: string) => string
}

const fileChanges: FileChangesText = { open: (path) => `Open the diff of ${path}` }

/** InkSwatches: the colours a project's mark can be drawn in. */
interface InkSwatchesText {
  label: string
  /** Each ink's name. */
  inks: Record<'clay' | 'ochre' | 'sand' | 'olive' | 'moss' | 'teal' | 'slate' | 'indigo' | 'plum' | 'rose' | 'brick' | 'umber', string>
  /** An ink another project has, by its name. */
  whose: (ink: string, project: string) => string
}

const inkSwatches: InkSwatchesText = {
  label: 'Colour',
  inks: {
    clay: 'Clay',
    ochre: 'Ochre',
    sand: 'Sand',
    olive: 'Olive',
    moss: 'Moss',
    teal: 'Teal',
    slate: 'Slate',
    indigo: 'Indigo',
    plum: 'Plum',
    rose: 'Rose',
    brick: 'Brick',
    umber: 'Umber',
  },
  whose: (ink, project) => `${ink}, ${project}’s`,
}

/** MergeButton: Merge, and where a merge stands once pressed. */
interface MergeButtonText {
  merge: string
  more: string
  options: string
  withoutQueue: string
  bypassNote: string
  merging: string
  queued: string
  merged: string
  /** While its checks still run: merged by Althar's merge line once they pass. */
  whenGreen: string
  /** Pressed, waiting for its checks. */
  waiting: string
  /** Takes it out again, before it merges. */
  leave: string
}

const mergeButton: MergeButtonText = {
  merge: 'Merge',
  more: 'Other ways to merge',
  options: 'Merge options',
  withoutQueue: 'Merge without queue',
  bypassNote: 'Merge directly using your permission to bypass branch protections.',
  merging: 'Merging',
  queued: 'In the queue',
  merged: 'Merged',
  whenGreen: 'Merge when checks pass',
  waiting: 'Merges after checks',
  leave: 'Don’t merge',
}

/** NoteForm: a one-line note sent with an action. */
interface NoteFormText {
  /** What to write, as the field's placeholder and name. */
  placeholder: string
  /** The button that sends it: Send to the lead. */
  submit: string
  cancel: string
  /** Said when it is sent empty. */
  empty: string
}

const noteForm: NoteFormText = {
  placeholder: 'Add a note',
  submit: 'Send',
  cancel: 'Cancel',
  empty: 'Write a note first',
}

/** Select: one value from a list; a long list is searched. */
interface SelectText {
  search: string
  none: string
}

const select: SelectText = { search: 'Search', none: 'Nothing matches' }

/** SidePanel: a panel beside the thread. */
interface SidePanelText {
  close: string
  /** The key that closes it, shown in Close's tooltip. */
  closeKey: string
  back: string
}

const sidePanel: SidePanelText = { close: 'Close the panel', closeKey: 'esc', back: 'Back' }

/** StepTrack: a task's steps as a row of bars. */
interface StepTrackText {
  label: string
  /** Where each step stands, read after its name. */
  state: Record<'done' | 'now' | 'seen' | 'next', string>
}

const stepTrack: StepTrackText = {
  label: 'Steps',
  state: {
    done: 'done',
    now: 'now',
    seen: 'reached, then sent back',
    next: 'to come',
  },
}

export const primitives = {
  ask,
  branchSelect,
  checks,
  copyButton,
  dialog,
  fileChanges,
  inkSwatches,
  mergeButton,
  noteForm,
  select,
  sidePanel,
  stepTrack,
}
