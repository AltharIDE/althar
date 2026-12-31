import { join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { Effect } from 'effect'
import { afterAll, describe, it } from '@effect/vitest'

import { editorsHere, fileLink, openInEditor, OWN_APP } from '../../desktop/src/runtime/editors'

/*
 * Which editors are found on each system, and what each one's command is given, held where the Rust does the same
 * (`apps/runtime/crates/runtime/src/editors.rs`): `ALTHAR_WRITE_VECTORS=1` writes them.
 */

const kept = vectors(join(import.meta.dirname, '../crates/runtime/tests/vectors/editors.json'))
afterAll(() => kept.kept())

const EDITORS = [
  'cursor',
  'vscode',
  'windsurf',
  'zed',
  'sublime',
  'idea',
  'webstorm',
  'pycharm',
  'goland',
  'rustrover',
  'xcode',
  'nova',
  'bbedit',
  'emacs',
  'files',
  'finder',
]
const APPS = ['Cursor', 'Visual Studio Code', 'Windsurf', 'Zed', 'Sublime Text', 'IntelliJ IDEA', 'WebStorm', 'PyCharm', 'GoLand']
const MORE = ['RustRover', 'Xcode', 'Nova', 'BBEdit']
const COMMANDS = ['cursor', 'code', 'windsurf', 'zed', 'subl', 'idea', 'webstorm', 'pycharm', 'goland', 'rustrover', 'xcode']

const FILES = [
  '/w/Form.PDF',
  '/w/a.docx',
  '/w/a.jpg',
  '/w/a.jpeg',
  '/w/a.JPG',
  '/w/a.flac',
  '/w/.pdf',
  '/w/a.svg',
  '/w/a.xlsm',
  '/w/a.sh',
  '/w/A.app',
  '/w/a.pdf.command',
  '/w/a.html',
  '/w/pdf',
  '/w/a.pdf/b',
  '/w/a.pdf\n',
  '/w/a.',
]

describe('the editors here', () => {
  it('are found as each system keeps them', () => {
    const everyApp = [...APPS, ...MORE].map((app) => `/Applications/${app}.app`)
    const cases: ReadonlyArray<readonly [NodeJS.Platform, ReadonlyArray<string>]> = [
      ['darwin', []],
      ['darwin', everyApp],
      ['darwin', ['/Applications/Zed.app', '/Users/me/Applications/Cursor.app', '/Applications/VS Code.app']],
      ['linux', []],
      ['linux', COMMANDS],
      ['win32', ['code', 'zed']],
    ]
    for (const [system, has] of cases) {
      const there = new Set(has)
      const found = editorsHere(
        '/Users/me',
        (path) => there.has(path),
        system,
        (known) => (known.cli !== undefined && there.has(known.cli.name) ? known.cli.name : null),
      )
      // The file manager is there on every system, and its name is the words'.
      kept.vector(`found on ${system}, ${has.length} there`, { kind: 'found', system, has }, found.slice(0, -1))
    }
  })

  it('are told a folder, then a file and its line', async () => {
    const opened = async (editor: string, file: string | null, line: number | null) => {
      const started: Array<unknown> = []
      const out = {
        find: (name: string) => (name === '' ? null : `/usr/bin/${name}`),
        start: (command: string, args: ReadonlyArray<string>) => Effect.sync(() => started.push([command, args]) > 0),
        path: (path: string) => path,
      }
      await Effect.runPromise(openInEditor(editor, '/w', file, line, 'linux', out))
      kept.vector(`${editor}, ${JSON.stringify(file)}, ${line}`, { kind: 'opened', editor, folder: '/w', file, line }, started)
    }
    for (const editor of EDITORS) {
      await opened(editor, null, null)
      await opened(editor, '/w/src/a.ts', 12)
    }
    await opened('vscode', '/w/a.ts', null)
    await opened('zed', '/w/a.ts', 1.5)
    await opened(OWN_APP, null, null)
    for (const file of FILES) await opened(OWN_APP, file, null)
  })

  it('link to a file at a line', () => {
    for (const path of ['/w/a.ts', '/w/my app/a#b?.ts', "/w/é (1)/it's.ts"])
      kept.vector(`a link to ${path}`, { kind: 'link', scheme: 'zed', path, line: 12 }, fileLink('zed')(path, 12))
  })
})
