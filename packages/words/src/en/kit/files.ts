/* @althar/ui/files. */

import { formats } from '../../formats'

const { number, plural } = formats('en-GB')

/** What the viewer says, whatever it shows. */
interface FileViewerText {
  opening: string
  /** How far a file is read, where its size is known. */
  read: (read: string, total: string) => string
  /** Why it doesn't show, where its name says what it should have been. */
  trouble: Record<'gone' | 'away' | 'too-large' | 'password' | 'wrong-password' | 'damaged' | 'changed' | 'stopped', string>
  /** A locked Office file: only its own app asks for its password. */
  locked: string
  unplayable: string
  undrawn: string
  retry: string
  /** Opens it in the app its kind has on this computer. */
  openApp: string
  /** Its own app wasn't opened: there is none for its kind here, or the system refused. */
  unopened: string
  password: string
  unlock: string
  page: string
  of: (total: number) => string
  previousPage: string
  nextPage: string
  zoomIn: string
  zoomOut: string
  fit: string
  find: string
  findLabel: string
  found: (index: number, count: number, more: boolean) => string
  foundMany: (count: number) => string
  none: string
  looking: string
  previous: string
  next: string
  closeFind: string
  sheets: string
  cell: string
  noSheets: string
  before: string
  after: string
  versions: string
  notes: string
  slideHidden: string
  /** A code cell's number, or that it was never run. */
  ran: (count: number | null) => string
  errorOutput: string
  rows: (count: number) => string
  empty: string
  uncopied: string
  tooMany: string
}

const fileViewer: FileViewerText = {
  opening: 'Opening…',
  read: (read, total) => `${read} of ${total}`,
  trouble: {
    gone: 'This file isn’t there any more.',
    away: 'The computer it’s on can’t be reached.',
    'too-large': 'It’s too large to show here.',
    password: 'It’s locked with a password.',
    'wrong-password': 'That isn’t its password.',
    damaged: 'It can’t be read: it may be damaged, or not what its name says.',
    changed: 'It changed while it was being read.',
    stopped: 'It took more memory or time than there was.',
  },
  locked: 'It’s locked with a password, which only its own app can ask for.',
  unplayable: 'It can’t be played here.',
  undrawn: 'This page can’t be drawn.',
  retry: 'Try again',
  openApp: 'Open in its app',
  unopened: 'No app on this computer opened it.',
  password: 'Password',
  unlock: 'Open',
  page: 'Page',
  of: (total) => `of ${number(total)}`,
  previousPage: 'Previous page',
  nextPage: 'Next page',
  zoomIn: 'Zoom in',
  zoomOut: 'Zoom out',
  fit: 'Fit the width',
  find: 'Find',
  findLabel: 'Find in this file',
  found: (index, count, more) => `${number(index)} of ${number(count)}${more ? '+' : ''}`,
  foundMany: (count) => number(count),
  none: 'None',
  looking: 'Looking…',
  previous: 'Previous match',
  next: 'Next match',
  closeFind: 'Close find',
  sheets: 'Sheets',
  cell: 'Cell',
  noSheets: 'This workbook has no sheets to show.',
  before: 'Before',
  after: 'After',
  versions: 'Before or after the change',
  notes: 'Notes',
  slideHidden: 'Hidden slide',
  ran: (count) => (count === null ? ' ' : String(count)),
  errorOutput: 'Error',
  rows: (count) => plural(count, { one: '1 row', other: `${number(count)} rows` }),
  empty: 'Nothing in this file.',
  uncopied: 'These cells couldn’t be copied.',
  tooMany: 'Choose fewer than 200,000 cells to copy.',
}

export const files = { fileViewer }
