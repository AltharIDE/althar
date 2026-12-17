/* Artifacts: a project’s Artifacts view. */

import { formats } from '../../../formats'

const { number, plural } = formats('en-GB')

/** Artifacts: what a project’s agents made to keep. */
interface ArtifactsText {
  title: string
  table: string
  kind: string
  /** The kind menu's choice of every kind. */
  all: string
  /** Each kind, as the kind menu names those of it. */
  kindsOf: Readonly<Record<'boards' | 'html' | 'markdown' | 'mermaid' | 'svg' | 'picture' | 'file', string>>
  search: string
  /** The field's ×. */
  clear: string
  /** The best matches dropped under the field as you type. */
  found: string
  /** The order while something is typed: the best match first. */
  best: string
  /** The menu of the order and Filter, and how many filters are on. */
  view: string
  filters: (n: number) => string
  columns: Readonly<Record<'title' | 'kind' | 'versions' | 'comments' | 'by' | 'updated', string>>
  none: string
  noMatch: (words: string) => string
  emptyTitle: string
  empty: string
  layout: string
  cards: string
  list: string
  filter: string
  saved: string
  commented: string
  sort: string
  sorts: Readonly<Record<'updated' | 'title' | 'comments', string>>
  versions: (n: number) => string
  openComments: (n: number) => string
  inGit: (path: string) => string
  savingTo: (path: string) => string
  saveFailed: string
  /** An artifact its own chat is still drawing the first version of. */
  drawing: string
  /** One whose chat stopped before publishing a first version. */
  undrawn: string
  /** Its latest version is new to you: its number, or 1 for a first. */
  fresh: (version: number) => string
  /** ⋯ and what it offers. */
  more: string
  open: string
  saveTo: string
  download: string
  markSeen: string
  /** ⋯'s Delete, and what it asks first. */
  delete: string
  deleteTitle: (title: string) => string
  deleteWords: string
  deleteDrawing: string
  deleteInGit: (path: string) => string
  cancel: string
  confirmDelete: string
  /** Read after a title in the table, for one that is new to you. */
  alsoFresh: (fresh: string) => string
  /** The sentences of the delete warning, put together. */
  sentences: (each: readonly string[]) => string
}

export const artifacts: ArtifactsText = {
  title: 'Artifacts',
  table: 'The project’s artifacts',
  kind: 'Kind',
  all: 'All kinds',
  kindsOf: {
    boards: 'Boards',
    html: 'Pages',
    markdown: 'Documents',
    mermaid: 'Diagrams',
    svg: 'Drawings',
    picture: 'Pictures',
    file: 'Files',
  },
  search: 'Find an artifact',
  clear: 'Clear',
  found: 'Best matches',
  best: 'Best match',
  view: 'View',
  filters: (n) => plural(n, { one: '1 filter', other: `${number(n)} filters` }),
  columns: { title: 'Name', kind: 'Kind', versions: 'Versions', comments: 'Comments', by: 'Made by', updated: 'Updated' },
  none: 'none',
  noMatch: (words) => `Nothing matches “${words}”.`,
  emptyTitle: 'No artifacts yet',
  empty: 'Mockups, diagrams and charts your agents draw are kept here.',
  layout: 'Show as',
  cards: 'Cards',
  list: 'List',
  filter: 'Filter',
  saved: 'Saved to a repository',
  commented: 'With open comments',
  sort: 'Sort',
  sorts: { updated: 'Updated', title: 'Name', comments: 'Open comments' },
  versions: (n) => plural(n, { one: '1 version', other: `${number(n)} versions` }),
  openComments: (n) => plural(n, { one: '1 open comment', other: `${number(n)} open comments` }),
  inGit: (path) => `In git at ${path}`,
  savingTo: (path) => `Saving to ${path}`,
  saveFailed: 'Saving failed',
  drawing: 'Drawing the first version',
  undrawn: 'Not drawn yet',
  fresh: (version) => (version > 1 ? `v${version} new` : 'New'),
  more: 'More',
  open: 'Open',
  saveTo: 'Save to repo…',
  download: 'Download…',
  markSeen: 'Mark as seen',
  delete: 'Delete…',
  deleteTitle: (title) => `Delete “${title}”?`,
  deleteWords: 'Its versions and comments go with it. This can’t be undone.',
  deleteDrawing: 'Its chat stops. This can’t be undone.',
  deleteInGit: (path) => `The copy in ${path} stays in git.`,
  cancel: 'Cancel',
  confirmDelete: 'Delete',
  alsoFresh: (fresh) => `, ${fresh}`,
  sentences: (each) => each.join(' '),
}
