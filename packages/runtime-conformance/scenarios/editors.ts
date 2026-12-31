import type { Scenario, Step } from '../src/index'

const BOOKS = '$books.id'

/** Where the task's folder is, and its repository's in it. */
const at = '$worktrees/books/open-it/ledger' as const

/**
 * A program that keeps what it was started with, in a file of its own by the name of what it was given last, whole as it
 * comes: an editor isn't waited for, so its file is.
 */
const KEEPS = `#!/bin/sh
for last; do :; done
made=$(mktemp)
{ basename "$0"; printf '%s\\n' "$@"; } > "$made"
mv "$made" "$HOME/opened/$(basename "$last")"
`

/** What an editor started with, by the last part of what it was given last. */
const opened = (name: string): Step => ({ there: `$made.~/opened/${name}` })

const inTask = (editor: string, more: { readonly path?: string; readonly line?: number } = {}) =>
  ({ call: 'OpenInEditor', with: { taskId: '$task.id', editor, ...more } }) as const

const code = (editor: string, path: string, line?: number) =>
  ({ call: 'OpenCode', with: { threadId: '$task.threadId', editor, path, ...(line === undefined ? {} : { line }) } }) as const

/**
 * A task's files opened in the person's editors, with programs of the scenario's own in place of this computer's: VS Code's
 * command, and what hands a file on, a Mac's `open` and Linux's `xdg-open`.
 */
export const editors: ReadonlyArray<Scenario> = [
  {
    name: 'a task’s files opened in the editors here, at a line, and nothing out of its folder',
    seed: 'opened',
    folders: {
      '~': { files: { 'bin/code': KEEPS, 'bin/open': KEEPS, 'bin/xdg-open': KEEPS, 'opened/': '' } },
      books: {},
      'books/ledger': { git: 'committed', files: { 'src/one.ts': 'export {}\n', 'src/two.ts': 'export {}\n' } },
    },
    steps: [
      { call: 'ListEditors' },
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Open it', repositories: ['ledger'] }, keep: 'task' },
      {
        byHand: [
          { write: `${at}/out/report.pdf`, text: 'a report\n' },
          { write: `${at}/out/page.svg`, text: '<svg/>\n' },
        ],
      },
      { ...inTask('vscode'), command: 'the folder' },
      opened('ledger'),
      // Said again, it isn't opened again.
      { byHand: [{ erase: '$made.~/opened/ledger' }] },
      { ...inTask('vscode'), command: 'the folder' },
      inTask('vscode', { path: 'src/one.ts', line: 12 }),
      opened('one.ts:12'),
      inTask('vscode', { path: 'src/two.ts' }),
      opened('two.ts:1'),
      // One not there is the editor's to make.
      inTask('vscode', { path: 'src/none.ts', line: 3 }),
      opened('none.ts:3'),
      inTask('vscode', { path: '../elsewhere' }),
      inTask('emacs'),
      // The file manager shows a file, and a document opens in its own app; what opening might run doesn't.
      inTask('files', { path: 'src/one.ts' }),
      inTask('app', { path: 'out/report.pdf' }),
      inTask('app', { path: 'out/page.svg' }),
      inTask('app'),
      { call: 'OpenInEditor', with: { taskId: 'task_missing', editor: 'vscode' }, refused: true },
      code('vscode', 'src/one.ts', 7),
      opened('one.ts:7'),
      code('vscode', `${at}/src/two.ts`, 8),
      opened('two.ts:8'),
      code('app', 'out/report.pdf'),
      code('vscode', '../../beside/report.md'),
      // Not there, as on another branch: the folder alone.
      opened('ledger'),
      { byHand: [{ erase: '$made.~/opened/ledger' }] },
      code('vscode', 'src/none.ts', 9),
      opened('ledger'),
      { call: 'OpenCode', with: { threadId: 'thread_missing', editor: 'vscode', path: 'src/one.ts' }, refused: true },
    ],
  },
]
