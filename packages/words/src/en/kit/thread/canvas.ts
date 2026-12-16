/* @althar/ui/thread: the canvas and its artifacts. */

import { formats } from '../../../formats'

const { plural } = formats('en-GB')

/** What a kind of canvas is called, as its facts say it. */
const canvasKinds = {
  markdown: 'Document',
  mermaid: 'Diagram',
  svg: 'Drawing',
  picture: 'Picture',
  file: 'File',
  html: 'Page',
  boards: 'Boards',
}

/** A canvas an agent drew or opened, in its turn. */
interface CanvasLineText {
  published: string
  opened: string
  version: (n: number) => string
  open: (title: string) => string
  kinds: Readonly<Record<keyof typeof canvasKinds, string>>
}

const canvasLine: CanvasLineText = {
  published: 'Drew',
  opened: 'Opened',
  version: (n) => `v${n}`,
  open: (title) => `Open ${title} beside the conversation`,
  kinds: canvasKinds,
}

/** A canvas's name and ways, floating on it. */
const canvasChip = {
  open: (title: string) => `Open ${title}`,
  comment: 'Comment',
  close: 'Close',
}

/** An artifact's top row. */
interface ArtifactHeadText {
  back: string
  /** The menu of the project's artifacts its name opens. */
  others: string
  /** One its chat is still drawing the first version of. */
  drawing: string
  /** One whose chat stopped before publishing a first version. */
  undrawn: string
}

const artifactHead: ArtifactHeadText = {
  back: 'Artifacts',
  others: 'The project’s artifacts',
  drawing: 'Drawing',
  undrawn: 'Not drawn yet',
}

/** A canvas beside the conversation. */
interface CanvasPanelText {
  version: (n: number, of: number) => string
  older: string
  newer: string
  latest: string
  /** A newer version is out while an older one shows. */
  newerOut: (n: number) => string
  show: string
  notLatest: string
  comment: string
  commentOn: (version: number) => string
  commentOnWords: (words: string) => string
  add: string
  sent: (n: number) => string
  answered: string
  /** A comment's pin on a board, by its number. */
  pin: (n: number) => string
  onVersion: (n: number) => string
  reload: string
  kinds: Readonly<Record<keyof typeof canvasKinds, string>>
  /** The canvas couldn't be read, before its words. */
  failed: string
}

const canvasPanel: CanvasPanelText = {
  version: (n, of) => (n === of ? `v${n}` : `v${n} of ${of}`),
  older: 'Older version',
  newer: 'Newer version',
  latest: 'Latest',
  newerOut: (n) => `v${n} is out`,
  show: 'Show',
  notLatest: 'Not the latest',
  comment: 'Comment',
  commentOn: (version) => `Comment on v${version}`,
  commentOnWords: (words) => `Comment on “${words}”`,
  add: 'Add to message',
  sent: (n) => plural(n, { one: '1 comment', other: `${n} comments` }),
  answered: 'Answered',
  pin: (n) => `Pin ${n}`,
  onVersion: (n) => `on v${n}`,
  reload: 'Load again',
  kinds: canvasKinds,
  failed: 'Althar couldn’t read this canvas.',
}

/** Saving an artifact to a repository. */
interface SaveToRepoText {
  saveTo: (title: string, repository: string) => string
  inGit: (title: string) => string
  at: (version: number, repository: string, commit: string) => string
  saving: string
  stop: string
  newTag: string
  inGitTag: string
  movesTag: string
  home: string
  pick: (why: string) => string
  fromNow: string
  settings: string
  elsewhere: string
  back: string
  repository: string
  find: string
  folders: (repository: string) => string
  loading: string
  none: string
  name: string
  save: (repository: string) => string
  move: string
  commit: (version: number) => string
  again: string
  pullRequest: (n: number) => string
  /** The twist that opens or closes a folder of the tree, for a screen reader. */
  openFolder: (folder: string) => string
  closeFolder: (folder: string) => string
}

const saveToRepo: SaveToRepoText = {
  saveTo: (title, repository) => `Save ${title} to ${repository}`,
  inGit: (title) => `${title} in git`,
  at: (version, repository, commit) => `v${version} in ${repository} at ${commit}`,
  saving: 'Saving…',
  stop: 'Stop saving',
  newTag: 'New',
  inGitTag: 'In git',
  movesTag: 'Moves here',
  home: 'The project’s place for artifacts',
  pick: (why) => `Althar’s pick: ${why.charAt(0).toLowerCase()}${why.slice(1)}`,
  fromNow: 'Save artifacts here from now on',
  settings: 'Settings',
  elsewhere: 'Somewhere else',
  back: 'Back',
  repository: 'Repository',
  find: 'Find a folder',
  folders: (repository) => `Folders in ${repository}`,
  loading: 'Reading its folders…',
  none: 'No folder has those words.',
  name: 'Its folder’s name',
  save: (repository) => `Save to ${repository}`,
  move: 'Move it',
  commit: (version) => `Commit v${version}`,
  again: 'Try again',
  pullRequest: (n) => `#${n}`,
  openFolder: (folder) => `Open ${folder}`,
  closeFolder: (folder) => `Close ${folder}`,
}

/** One board of a canvas of boards, downloaded on its own. */
interface BoardDownloadText {
  label: (board: string) => string
  busy: string
  failed: string
  again: string
  format: string
  size: string
  own: string
  scale: (scale: number) => string
  pixels: (width: number, height: number) => string
  formats: Record<'png' | 'jpg' | 'pdf' | 'svg', string>
  whole: Record<'pdf' | 'svg', string>
}

const boardDownload: BoardDownloadText = {
  label: (board) => `Download ${board}`,
  busy: 'Downloading…',
  failed: 'Couldn’t download it',
  again: 'Try again',
  format: 'Format',
  size: 'Size',
  own: 'Its own size',
  scale: (scale) => `${scale}×`,
  pixels: (width, height) => `${width} × ${height}`,
  formats: { png: 'PNG', jpg: 'JPG', pdf: 'PDF', svg: 'SVG' },
  whole: { pdf: 'PDF, at its own size', svg: 'Its SVG, as drawn' },
}

/** An artifact while its chat draws the first version. */
const artifactDrawing = {
  kicker: 'First version',
}

/** An artifact in the thread that started it. */
const artifactPicture = {
  open: 'Open',
  beside: 'Beside',
  openNamed: (title: string) => `Open ${title}`,
  drawing: 'Drawing',
  asks: 'Asks you',
  notDrawn: 'Not drawn yet',
  drawingNext: (version: number) => `Drawing v${version}`,
  version: (version: number, when: string | undefined) => (when === undefined ? `v${version}` : `v${version} · ${when}`),
  arrived: (version: number) => `Its chat drew v${version}`,
  below: (version: number) => `v${version} below`,
}

/** A canvas of boards' controls, floating over them. */
interface BoardsControlsText {
  pages: string
  everyPage: string
  boards: string
  every: string
  one: string
  before: string
  after: string
  of: (n: number, all: number) => string
  tools: string
  point: string
  hand: string
  use: string
  zoom: string
  zoomIn: string
  zoomOut: string
  fit: string
  fitOne: string
  percent: (zoom: number) => string
  /** A menu's button, for a screen reader: what it chooses, and what is chosen. */
  named: (what: string, value: string) => string
}

const boardsControls: BoardsControlsText = {
  pages: 'Pages',
  everyPage: 'Every page',
  boards: 'Boards',
  every: 'Every board',
  one: 'One board at a time',
  before: 'Board before',
  after: 'Next board',
  of: (n, all) => `${n} of ${all}`,
  tools: 'Tools',
  point: 'Point at a part',
  hand: 'Move around',
  use: 'Use the boards',
  zoom: 'Zoom',
  zoomIn: 'Zoom in',
  zoomOut: 'Zoom out',
  fit: 'Fit every board',
  fitOne: 'Fit the board',
  percent: (zoom) => `${Math.round(zoom * 100)}%`,
  named: (what, value) => `${what}: ${value}`,
}

export const canvas = {
  canvasKinds,
  canvasLine,
  canvasChip,
  artifactHead,
  canvasPanel,
  saveToRepo,
  boardDownload,
  artifactDrawing,
  artifactPicture,
  boardsControls,
}
