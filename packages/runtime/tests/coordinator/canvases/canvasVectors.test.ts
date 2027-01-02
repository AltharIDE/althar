import {
  BOARDS_ENTRY,
  canvasKindOf,
  canvasMediaTypeOf,
  isCanvasName,
  isFileEntry,
  isReservedCanvasPath,
  manifestBytes,
  readBoards,
} from '@althar/contracts'
import { ConnectorFailed } from '@althar/connectors'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from 'vitest'

import { isCopyPath, manifestOf } from '../../../src/coordinator/canvases/canvasFiles'
import { emptyForPullRequest, problemIn, safePath, unknownStart } from '../../../src/coordinator/canvases/canvasGit'
import { titleFromName, entryAmong } from '../../../src/coordinator/canvases/canvases'
import { GitFailed } from '../../../src/kit/errors/errors'
import { ToolRefused } from '../../../src/kit/errors/toolErrors'
import { drawnOf, fileAt, pathAsked } from '../../../src/store/artifacts/canvasLook'

/*
 * What a canvas may be, how a look reads what it was asked, and what the person is told of a save that didn't go, for the
 * Rust to say the same (apps/runtime/crates/coordinator/src/canvases/tests.rs).
 */

const FILE = new URL('../../../../../apps/runtime/crates/coordinator/tests/vectors/canvases.json', import.meta.url)
const file = (path: string, text = path) => ({ path, bytes: new TextEncoder().encode(text) })

const NAMES = ['login-flow', 'a', '9', 'Login', 'login--flow', '-login', 'login-', 'login flow', 'é', '', 'x'.repeat(60), 'x'.repeat(61)]
const COPIES = [
  'flow@1',
  'flow@0',
  'flow@01',
  'flow@123456789',
  'flow@1234567890',
  'flow@4-2',
  'flow@4-1',
  'flow@4-10',
  'flow@4-02',
  'flow@',
  'flow@4-',
  '@4',
  'flow@4@5',
  'fl/ow',
  'flow@4-2-3',
]
const PATHS = [
  BOARDS_ENTRY,
  'deep/canvas.json',
  'a.md',
  'A.MARKDOWN',
  'a.mmd',
  'a.mermaid',
  'a.svg',
  'a.PNG',
  'a.jpeg',
  'a.webp',
  'a.htm',
  'a.html',
  'a.pdf',
  'a.docx',
  'a.csv',
  'a.tsv',
  'a.mov',
  'a.flac',
  'a.avif',
  'a.ico',
  'a.js',
  'a.mjs',
  'a.map',
  'a.txt',
  'a.xml',
  'a.woff2',
  'a.wasm',
  'a.mp4',
  'a.wav',
  'a.tar.gz',
  'a.',
  'a',
  '.html',
  'a.p-g',
  'a.html/b',
  '.althar',
  '.althar/x',
  '.altharx',
]
const SAFE = [
  'design',
  '.git/a',
  '.GIT',
  'a/.git',
  'git~1',
  'git~10/x',
  'git~0',
  'con',
  'CON.txt',
  'console',
  'com¹',
  'lpt9.a',
  'a.',
  'a ',
  'a:b',
  'a\\b',
  'a//b',
  '/a',
  'a/',
  '..',
  'a\u200bb',
  'é/ü',
  'a\tb',
]

const board = (more: object = {}) => ({ name: 'Desktop', file: 'a.html', width: 1440, height: 900, ...more })
const page = (more: object = {}) => ({ name: 'Checkout', boards: [board()], ...more })
const BOARDS: ReadonlyArray<unknown> = [
  '{',
  [],
  null,
  {},
  { pages: [] },
  { boards: [] },
  { boards: [board()] },
  { name: ' ', boards: [board()] },
  { name: ' Mine ', boards: [board({ file: './a.html' })] },
  { pages: Array.from({ length: 41 }, (_, at) => page({ name: `Page ${at}` })) },
  { pages: ['x'] },
  { pages: [{ name: 'x' }] },
  { pages: [page({ name: '' })] },
  { pages: [page({ name: '🙂'.repeat(41) })] },
  { pages: [page({ name: '🙂'.repeat(40) })] },
  { pages: [page(), page({ name: ' Checkout ' })] },
  { pages: [page({ boards: [] })] },
  { pages: [page({ boards: [1] })] },
  { pages: [page({ boards: [board({ name: 3 })] })] },
  { pages: [page({ boards: [board(), board()] })] },
  { pages: [page({ boards: [board({ file: undefined })] })] },
  { pages: [page({ boards: [board({ file: 'a.md' })] })] },
  { pages: [page({ boards: [board({ file: 'b.PNG' })] })] },
  { pages: [page({ boards: [board({ file: 'A.HTML' })] })] },
  { pages: [page({ boards: [board({ width: 119 })] })] },
  { pages: [page({ boards: [board({ height: 10_001 })] })] },
  { pages: [page({ boards: [board({ width: 390.5 })] })] },
  { pages: [page({ boards: [board({ width: '390' })] })] },
  { pages: [page({ boards: Array.from({ length: 121 }, (_, at) => board({ name: `Board ${at}` })) })] },
  {
    pages: [
      page({ boards: [board(), board({ name: 'Phone', file: 'b.PNG', width: 390, height: 844 })] }),
      page({ name: 'Basket', boards: [board({ name: 'Phone' })] }),
    ],
  },
]

const drawing = [file('a.html'), file('b.PNG'), file('notes.md'), file('a.pdf'), file('flow.mmd')]
const both = [...drawing, file(BOARDS_ENTRY, JSON.stringify(BOARDS.at(-1)))]
const nothing = { page: null, board: null, file: null, width: null, height: null, fullPage: false }
const LOOKS: ReadonlyArray<readonly [ReadonlyArray<{ path: string; bytes: Uint8Array }>, string | null, object]> = [
  [drawing, null, {}],
  [both, null, {}],
  [both, BOARDS_ENTRY, { board: 'Phone' }],
  [both, BOARDS_ENTRY, { board: 'Phone', page: 'Basket', width: 500 }],
  [both, BOARDS_ENTRY, { page: 'Basket' }],
  [both, BOARDS_ENTRY, { page: 'Nowhere' }],
  [both, BOARDS_ENTRY, { board: 'Tablet' }],
  [both, BOARDS_ENTRY, { board: 'Desktop', page: 'Basket' }],
  [drawing, BOARDS_ENTRY, {}],
  [drawing, 'a.html', { fullPage: true }],
  [drawing, 'a.html', { file: 'b.PNG', width: 300, height: 200 }],
  [drawing, 'a.html', { file: 'c.png' }],
  [drawing, 'gone.html', {}],
  [drawing, 'notes.md', {}],
  [drawing, 'flow.mmd', {}],
  [drawing, 'a.pdf', {}],
  [drawing, 'b.PNG', {}],
]
const URLS = [
  '/s/',
  '/s',
  '/s?x=1',
  '//s/a.html#top',
  '/s/deep/a%20b.html',
  '/s/%zz',
  '/s/%C3%A9.html',
  '/s/%C3',
  '/s/../a',
  '/s/%2e%2e/a',
  '/other/a',
  '/sx/a',
  '',
]
const AT: ReadonlyArray<readonly [string, string | null]> = [
  ['', 'a.html'],
  ['', null],
  ['', 'gone.html'],
  ['a.html', null],
  ['deep', null],
  ['deep/', null],
  ['a.html/', null],
  ['nowhere', null],
]
const ENTRIES: ReadonlyArray<readonly [ReadonlyArray<string>, string | null]> = [
  [['a.md', 'b.md'], 'b.md'],
  [['a.md', 'b.md'], 'c.md'],
  [['a.xyz'], null],
  [['README.md', 'index.html', 'index.md'], null],
  [['README.md', BOARDS_ENTRY], null],
  [['x', 'y'], null],
]

const git = (stderr: string, more: Partial<{ timedOut: boolean; reason: string }> = {}) =>
  new GitFailed({ args: ['push'], cwd: '/tmp', stderr, ...more })
const refusal = { product: 'github', message: 'No.' } as const
/** Each fault, how it is told, and what it is. */
const FAULTS = [
  { refused: 'In its own words.' },
  { host: 'unauthorized' },
  { host: 'forbidden' },
  { stderr: '' },
  { stderr: 'remote: error: GH006: Protected branch update failed' },
  { stderr: 'remote: Changes must be made through a pull request.' },
  { stderr: 'fatal: Authentication failed for https://example.test/' },
  { stderr: 'git@github.test: Permission denied (publickey).' },
  { stderr: ' ! [rejected] main -> main (fetch first)' },
  { stderr: ' ! [rejected] main -> main (stale info)' },
  { stderr: ' ! [remote rejected] main -> main (pre-receive hook declined)' },
  { stderr: 'remote: permission denied to write' },
  { stderr: 'warning: slow', timedOut: true },
  { stderr: "fatal: couldn't find remote ref refs/heads/main\n" },
  { stderr: 'remote: Enumerating objects\nerror: object file is empty.\nhint: run git fsck\n' },
  { stderr: 'remote: something went wrong\nhint: try again\n' },
  { stderr: '\nhint: only a hint\n' },
  { stderr: '\n  hint: only a hint\n', reason: 'spawn git ENOENT' },
  { stderr: `fatal: ${'x'.repeat(400)}` },
  { stderr: 'fatal: It ends so. . .' },
] as const
const STEPS = ['fetch', 'push', 'connect', 'save the files'] as const
const faultOf = (one: (typeof FAULTS)[number]) =>
  'refused' in one
    ? new ToolRefused({ message: one.refused })
    : 'host' in one
      ? new ConnectorFailed({ ...refusal, reason: one.host })
      : git(one.stderr, 'timedOut' in one ? { timedOut: true } : 'reason' in one ? { reason: one.reason } : {})

describe('canvases, for the Rust', () => {
  const kept = vectors(FILE)
  afterAll(() => kept.kept())
  /** What each input answers, by what it is asked. */
  const each = <A>(name: string, inputs: ReadonlyArray<A>, answer: (input: A) => unknown) => {
    for (const [at, input] of inputs.entries()) kept.vector(`${name} ${at + 1}`, input, answer(input) ?? null)
  }

  it('names, kinds, types and paths', () => {
    each('name', NAMES, isCanvasName)
    each('copy', [...NAMES, ...COPIES], isCopyPath)
    each('path', PATHS, (path) => [canvasKindOf(path), canvasMediaTypeOf(path), isFileEntry(path), isReservedCanvasPath(path)])
    each('safe', SAFE, safePath)
    each('title', ['login-flow', 'a', '9-lives'], titleFromName)
    each('entry', ENTRIES, ([paths, latest]) =>
      entryAmong(
        paths.map((path) => file(path)),
        latest,
      ),
    )
  })

  it('a manifest’s bytes', () => {
    each('manifest', [['b.md', 'B.md', 'é.md', '🙂.md', '\uff5e.md', 'a/"quoted".html']], (paths) =>
      new TextDecoder().decode(
        manifestBytes(
          manifestOf(
            'b.md',
            paths.map((path) => file(path)),
          ),
        ),
      ),
    )
  })

  it('boards, read or refused', () => {
    const there = new Set(['a.html', 'b.PNG'])
    each(
      'boards',
      BOARDS.map((one) => (typeof one === 'string' ? one : JSON.stringify(one))),
      (words) => readBoards(words, (path) => there.has(path)),
    )
  })

  it('what a look draws, and serves', () => {
    for (const [at, [files, entry, more]] of LOOKS.entries()) {
      const asked = { ...nothing, ...more }
      const held = files.map((one) => [one.path, new TextDecoder().decode(one.bytes)])
      kept.vector(`look ${at + 1}`, [held, entry, asked], drawnOf(files, entry, asked))
    }
    each('asked', URLS, (url) => pathAsked(url, 's'))
    const there = new Set(['a.html', 'deep/index.html'])
    each('at', AT, ([path, entry]) => fileAt(there, path, entry))
  })

  it('what is said of a save that didn’t go', () => {
    for (const [at, one] of FAULTS.entries())
      each(
        `fault ${at + 1}`,
        STEPS.map((step) => ({ ...one, step })),
        ({ step }) => problemIn('ledger', 'main', step, faultOf(one)),
      )
    each('empty', ['ledger'], (name) => [emptyForPullRequest(name), unknownStart(name)])
  })
})
