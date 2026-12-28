/* @althar/ui/thread: code, files and what is drawn from them. */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** Code the agent showed, in the thread. */
interface CodeBlockText {
  /** The block's name when it has no file. */
  label: (lang: string) => string
  lines: (from: number, to: number) => string
  changed: (n: number) => string
  /** Read before a changed line, for a screen reader. */
  changedLine: string
  open: string
}

const codeBlock: CodeBlockText = {
  label: (lang) => `${lang} code`,
  lines: (from, to) => `lines ${from}–${to}`,
  changed: (n) => `${n} changed`,
  changedLine: 'changed:',
  open: 'Open in editor',
}

/** A command to copy. */
const snippet = { showAll: 'Show all', less: 'Show less', copy: { copy: 'Copy command' } }

/** What a command printed. */
interface TerminalText {
  /** The sign before the command. */
  prompt: string
  showEarlier: (n: number) => string
  hideEarlier: string
  exit: (code: number) => string
  /** A command that ended having printed nothing. */
  empty: string
  /** Lines from its start that weren't kept, past what it shows. */
  omitted: (n: number) => string
}

const terminal: TerminalText = {
  prompt: '$',
  showEarlier: (n) => `Show ${n} earlier lines`,
  hideEarlier: 'Hide earlier lines',
  exit: (code) => `exit ${code}`,
  empty: 'No output',
  omitted: (n) => `${number(n)} earlier lines weren’t kept`,
}

interface DiffText {
  /** The group's name, when no label is given. */
  changes: string
  added: string
  removed: string
  /** A folded stretch of unchanged lines, which opens in place. */
  unchanged: (count: number) => string
  /** A line's number, where lines can be picked: picks it, to comment on. */
  pick: (line: number, removed: boolean) => string
}

const diff: DiffText = {
  changes: 'Changes',
  added: 'added',
  removed: 'removed',
  unchanged: (count) => plural(count, { one: 'Show 1 unchanged line', other: `Show ${count} unchanged lines` }),
  pick: (line, removed) => (removed ? `Comment on removed line ${line}` : `Comment on line ${line}`),
}

/** A tool call's row. */
interface ToolText {
  copy: { copy: string }
  /** After a declined call. */
  declined: string
  /** After a cancelled call. */
  cancelled: string
  /** The name of the link on the target. */
  openTarget: (target: string) => string
  exit: (code: number) => string
  /** Where the person allowed it, where that wasn't here: on their phone, say. */
  allowedFrom: (where: string) => string
  /** Where the person denied it, after "Denied". */
  deniedFrom: (where: string) => string
}

const tool: ToolText = {
  copy: { copy: 'Copy command' },
  declined: 'Denied',
  cancelled: 'Stopped',
  openTarget: (target) => `Open ${target}`,
  exit: (code) => `exit ${code}`,
  allowedFrom: (where) => `Allowed from ${where}`,
  deniedFrom: (where) => `from ${where}`,
}

/** A step's line across the thread. */
interface StepText {
  /** Where the step sits in the graph. */
  track: (n: number, of: number) => string
  /** Opens why the step was added. */
  why: string
  /** The button that opens a finished step's summary; aria-expanded says whether it is open. */
  detail: (label: string) => string
  thread: string
  openThread: (label: string) => string
}

const step: StepText = {
  track: (n, of) => `Step ${n} of ${of}`,
  why: 'by your rule',
  detail: (label) => `What ${label} found`,
  thread: 'Thread',
  openThread: (label) => `Open the thread of ${label}`,
}

/** A file's lines, read-only, with what a peek leaves out. */
interface CodeLinesText {
  /** Lines a peek leaves out, above or below those named. */
  hidden: (n: number, where: 'above' | 'below') => string
  /** What pressing the gap shows. */
  more: (n: number) => string
  all: (n: number) => string
  one: string
  /** Lines left out that weren't read here: the editor has them. */
  inEditor: string
  /** A gap of lines not read here: how many, then that the editor has them. In parts, in order. */
  notRead: (hidden: string, inEditor: string) => string[]
  /** A gap's button, for a screen reader: what it shows, and how many are left out. */
  gap: (more: string, hidden: string) => string
}

const codeLines: CodeLinesText = {
  hidden: (n, where) =>
    where === 'above'
      ? plural(n, { one: `${number(n)} line above`, other: `${number(n)} lines above` })
      : plural(n, { one: `${number(n)} line below`, other: `${number(n)} lines below` }),
  more: (n) => `Show ${n} more`,
  all: (n) => `Show all ${n}`,
  one: 'Show it',
  inEditor: 'in your editor',
  notRead: (hidden, inEditor) => [hidden, ', ', inEditor],
  gap: (more, hidden) => `${more}: ${hidden}`,
}

/** A name in what an agent wrote that names code. */
interface CodeRefText {
  /** The name's button, for a screen reader: what it opens. */
  open: (where: string) => string
}

const codeRef: CodeRefText = { open: (where) => `Open ${where}` }

/** A file an agent named: the peek over its name, and the panel beside the conversation. */
interface CodeViewText {
  /** The task's folder, as the peek says where it read it. */
  task: string
  now: string
  said: (ago: string) => string
  inTask: string
  changedHere: string
  byName: string
  show: string
  whenSaid: string
  whenSaidTip: string
  nowLabel: string
  nowTip: string
  file: string
  change: string
  changeTip: string
  rewritten: string
  seeNow: string
  gone: string
  asThey: string
  moved: (then: number, now: number) => string
  past: (line: number, name: string, lines: number) => string
  cut: (name: string, size: string, from: number, to: number, total: number) => string
  missingTitle: string
  missing: (where: string) => string
  missingWhere: { task: string; default: (branch: string) => string }
  near: string
  severalTitle: (n: number, name: string) => string
  several: string
  binaryTitle: string
  binary: (size: string) => string
  largeTitle: string
  large: (size: string) => string
  unreadable: string
  unchanged: string
  rendered: string
  renderedTip: string
  /** A drawing, a table or a notebook, as what it is. */
  shownTip: string
  /** A markdown file the task changed, as a page with what it changed marked. */
  changes: string
  changesTip: string
  source: string
  /** The key through a markdown file's ways: as a page, with its change marked, and its source. */
  showKey: string
  copy: string
  beside: string
  inEditor: (editor: string) => string
  /** `mod` is the system's key held as the name is clicked: ⌘, Ctrl. */
  orClick: (mod: string) => string
  before: string
  next: string
  at: (at: number, of: number) => string
  back: string
}

const codeView: CodeViewText = {
  task: 'this task',
  now: 'now',
  said: (ago) => `as it was when said, ${ago}`,
  inTask: 'in the task’s folder',
  changedHere: 'changed here',
  byName: 'found by its name',
  show: 'Show',
  whenSaid: 'When said',
  whenSaidTip: 'As it was when it was said',
  nowLabel: 'Now',
  nowTip: 'As it is now',
  file: 'File',
  change: 'Change',
  changeTip: 'What the task changed in it',
  rewritten: 'Rewritten since; shown as they were',
  seeNow: 'See it now',
  gone: 'Those lines were rewritten since',
  asThey: 'As they were',
  moved: (then, now) => `Line ${then} then is line ${now} now`,
  past: (line, name, lines) => `Line ${line} is past the end: ${name} has ${lines} lines`,
  cut: (_name, _size, from, to, total) => `Lines ${number(from)}–${number(to)} of ${number(total)}`,
  missingTitle: 'There’s no such file',
  missing: (where) => `Nothing is at this path ${where}.`,
  missingWhere: { task: 'in the task’s folder', default: (branch) => `on ${branch}` },
  near: 'Files of nearly that name:',
  severalTitle: (n, name) => `${n} files are called ${name}`,
  several: 'Pick one:',
  binaryTitle: 'Not text',
  binary: (size) => `It is ${size}.`,
  largeTitle: 'Too large to show',
  large: (size) => `It is ${size}. Open it in your editor.`,
  unreadable: 'Couldn’t read this file.',
  unchanged: 'The task didn’t change this file.',
  rendered: 'Rendered',
  renderedTip: 'As a page',
  shownTip: 'As it looks',
  changes: 'Changes',
  changesTip: 'As a page, with what the task changed marked',
  source: 'Source',
  showKey: 'm',
  copy: 'Copy path',
  beside: 'Open beside',
  inEditor: (editor) => `Open in ${editor}`,
  orClick: (mod) => `Or ${mod}-click its name`,
  before: 'The reference before',
  next: 'The next reference',
  at: (at, of) => `${at} of ${of}`,
  back: 'Back to the document',
}

/** How big a file is, in words. */
const fileSize = {
  bytes: (n: number) => `${n} bytes`,
  kilobytes: (n: number) => `${n} KB`,
  /** `n` comes written, to one decimal. */
  megabytes: (n: string) => `${n} MB`,
}

/** Markdown as agents write it. */
interface MarkdownText {
  /** Read after a link, since it opens outside. */
  newTab: string
  /** A task list item's box, for a screen reader. */
  done: string
  notDone: string
  /** What a change marks, for a screen reader: blocks it added, and text it took out. */
  added: string
  removed: string
}

const markdown: MarkdownText = {
  newTab: '(opens in a new tab)',
  done: 'done',
  notDone: 'not done',
  added: 'Added',
  removed: 'Removed',
}

/** A GitHub alert's name (`> [!NOTE]`), as its callout says it. */
const markdownAlerts = {
  note: 'Note',
  tip: 'Tip',
  important: 'Important',
  warning: 'Warning',
  caution: 'Caution',
}

/** A ```mermaid block, drawn. */
interface DiagramText {
  /** The drawing's name, for a screen reader and over it opened bigger. */
  name: string
  /** The switch to the diagram's source, and back. */
  source: string
  diagram: string
  bigger: string
  /** Said over mermaid's own error, where the source isn't a diagram it can draw. */
  failed: string
  /** Said under that, in place of mermaid's own error, where its source is longer than any that is drawn. */
  tooLong: (lines: number, most: number) => string
}

const diagram: DiagramText = {
  name: 'Diagram',
  source: 'Source',
  diagram: 'Diagram',
  bigger: 'Open bigger',
  failed: 'Couldn’t draw this diagram',
  tooLong: (lines, most) => `It has ${number(lines)} lines. The most drawn is ${number(most)}.`,
}

/** A small table the agent wrote. */
interface TableText {
  /** The region's name when there is no caption. */
  label: string
}

const table: TableText = { label: 'Table' }

/** A CSV or TSV in the side panel. */
interface TablePanelText {
  open: string
  /** Its ways to show: as a table, or its source as written. */
  show: string
  table: string
  tableTip: string
  source: string
  sourceTip: string
  /** The key through them. */
  showKey: string
  /** How many rows it has past its head. */
  rows: (n: number) => string
  /** The rows it shows of more than it holds: the first so many of all of them. */
  held: (shown: number, total: number) => string
  /** A table with nothing in it. */
  empty: string
  /** Its source can't be read: too large to show as written, or gone. */
  unsourced: string
}

const tablePanel: TablePanelText = {
  open: 'Open in editor',
  show: 'Show',
  table: 'Table',
  tableTip: 'As a table',
  source: 'Source',
  sourceTip: 'The file, as written',
  showKey: 'm',
  rows: (n) => plural(n, { one: '1 row', other: `${number(n)} rows` }),
  held: (shown, total) => `The first ${number(shown)} of ${number(total)} rows show here.`,
  empty: 'Nothing in this file.',
  unsourced: 'This file can’t be shown as written here. Open it in your editor.',
}

/** A document at reading width, in the side panel. */
interface DocPanelText {
  open: string
  /** A document with nothing in it. */
  empty: string
  /** A markdown file's ways to show: as a page; as a page with what the task changed marked; or its source. */
  show: string
  rendered: string
  renderedTip: string
  changes: string
  changesTip: string
  source: string
  sourceTip: string
  /** The key through them. */
  showKey: string
}

const docPanel: DocPanelText = {
  open: 'Open in editor',
  empty: 'Nothing in this document.',
  show: 'Show',
  rendered: 'Rendered',
  renderedTip: 'As a page',
  changes: 'Changes',
  changesTip: 'As a page, with what the task changed marked',
  source: 'Source',
  sourceTip: 'The markdown, as written',
  showKey: 'm',
}

/** Markdown written into the thread itself. */
interface DocumentText {
  sidePanel: string
  showAll: (hidden: number) => string
  showLess: string
  copy: { copy: string }
}

const documentWords: DocumentText = {
  sidePanel: 'Side panel',
  showAll: (n) => `Show all · ${n} more blocks`,
  showLess: 'Show less',
  copy: { copy: 'Copy markdown' },
}

/** A file it wrote. */
interface FileArtifactText {
  lines: (n: number) => string
  open: string
  readMore: string
  /** Opens one shown in the side panel with no preview here: a PDF, a workbook, a film. */
  view: string
  /** A file with nothing in it. */
  empty: string
  /** A table's rows and columns past those its preview shows. */
  moreRows: (n: number) => string
  moreColumns: (n: number) => string
  /** The preview's table, for assistive technology. */
  firstRows: string
}

const fileArtifact: FileArtifactText = {
  lines: (n) => plural(n, { one: '1 line', other: `${number(n)} lines` }),
  open: 'Open in editor',
  readMore: 'Read in the panel',
  view: 'View',
  empty: 'Empty file',
  moreRows: (n) => plural(n, { one: '1 more row', other: `${number(n)} more rows` }),
  moreColumns: (n) => plural(n, { one: '1 more column', other: `${number(n)} more columns` }),
  firstRows: 'First rows',
}

/** Pictures the agent made, side by side. */
interface ShotsText {
  label: string
  view: (name: string) => string
  /** The button that shows the rest of a long set. */
  showAll: (count: number) => string
  showFewer: string
}

const shots: ShotsText = {
  label: 'Screenshots',
  view: (name) => `View ${name} full size`,
  showAll: (count) => `Show all ${count}`,
  showFewer: 'Show fewer',
}

/** The screenshots a lead means the person to see. */
interface GalleryText {
  /** What a picture is called for opening it. */
  view: (caption: string) => string
  /** The line under a set that leaves out pictures shown before, by how many: alone, or after others. */
  retook: (n: number) => string
  alsoRetook: (n: number) => string
}

const gallery: GalleryText = {
  view: (caption) => `View ${caption} full size`,
  retook: (n) => `Retook ${n} shown earlier`,
  alsoRetook: (n) => `Also retook ${n} shown earlier`,
}

interface ImageViewText {
  /** Said in the picture's place when it couldn't be shown. */
  failed: string
}

const imageView: ImageViewText = { failed: 'Couldn’t show this image' }

/** Images at full size, over everything. */
interface LightboxText {
  play: string
  pause: string
  open: string
  close: string
  closeKey: string
  previous: string
  next: string
  /** Where this one is among the set: 2 of 5. */
  position: (n: number, of: number) => string
  /** Announced as another one shows. */
  moved: (name: string, n: number, of: number) => string
}

const lightbox: LightboxText = {
  play: 'Play recording',
  pause: 'Pause recording',
  open: 'Open in viewer',
  close: 'Close',
  closeKey: 'esc',
  previous: 'Previous image',
  next: 'Next image',
  position: (n, of) => `${n} of ${of}`,
  moved: (name, n, of) => `${name}, ${n} of ${of}`,
}

/** Download, over a picture. */
interface SavePictureText {
  label: string
  /** While the person picks where it goes, and it is written there. */
  busy: string
  saved: string
  /** It wasn't kept: why, and that pressing again tries again. */
  failed: (why: string) => string
}

const savePicture: SavePictureText = {
  label: 'Download',
  busy: 'Downloading…',
  saved: 'Downloaded',
  failed: (why) => `${why} Press to try again.`,
}

/** Why a picture wasn't kept, where saving it gave no reason of its own. */
const pictureNotSaved = 'Couldn’t save this picture.'

export const code = {
  codeBlock,
  snippet,
  terminal,
  diff,
  tool,
  step,
  codeLines,
  codeRef,
  codeView,
  fileSize,
  markdown,
  markdownAlerts,
  diagram,
  table,
  tablePanel,
  docPanel,
  document: documentWords,
  fileArtifact,
  shots,
  gallery,
  imageView,
  lightbox,
  savePicture,
  pictureNotSaved,
}
