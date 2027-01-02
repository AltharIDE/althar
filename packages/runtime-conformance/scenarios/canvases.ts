import type { Scenario } from '../src/index'
import type { ByHand } from '../src/process/home'
import { folders as hosted, started } from './pushes'
import { goesBy, type Step } from './turns'

/** One dot, as a GIF, whose every byte is a letter's. */
const DOT = 'GIF89a\x01\x00\x01\x00\x00\x00\x00;'

/** A project of the scenario's own, of one repository or, `pair`, two. */
export const books = {
  books: {},
  'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n' } },
} as const

const open: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
  { watch: ['$books.coordinatorThreadId'] },
]

/** Where the coordinator's copies of canvases are. */
const at = '$worktrees/books/.coordinator/.althar/canvases'

const writes = (files: Readonly<Record<string, string>>, folder: string = at): Step => ({
  byHand: Object.entries(files).map(([path, text]): ByHand => ({ write: `${folder}/${path}`, text })),
})

/** The canvas saved, straight to the ledger's default branch unless it is said. */
const saves = (more: Readonly<Record<string, unknown>>, refusedSo?: true): Step =>
  ({
    call: 'SaveCanvas',
    with: { canvasId: '$canvases.0.id', repositoryId: '$all.0.id', path: 'design/flow/', how: 'main', follow: false, ...more },
    ...(refusedSo ? { refused: true } : {}),
  }) as Step

/** Its save is over, one way or the other, with this version the next. */
const settles = (state: 'saved' | 'failed', next: number): ReadonlyArray<Step> => [
  { recorded: { last: 'canvas_saves', says: { state, next_version: next } } },
  { call: 'GetCanvas', with: { canvasId: '$canvases.0.id' } },
]

/** Someone else's commit on the default branch, pushed there. */
const theirs = (files: Readonly<Record<string, string>>): ReadonlyArray<ByHand> => [
  { git: ['pull', '-q', 'origin', 'main'], at: '$made.books/ledger' },
  ...Object.entries(files).map(([path, text]): ByHand => ({ write: `$made.books/ledger/${path}`, text })),
  { git: ['add', '-A'], at: '$made.books/ledger' },
  { git: ['commit', '-q', '-m', 'Theirs'], at: '$made.books/ledger' },
  { git: ['push', '-q', 'origin', 'main'], at: '$made.books/ledger' },
]

const says = (body: string, more: Readonly<Record<string, unknown>> = {}): Step =>
  ({ call: 'Send', with: { threadId: '$books.coordinatorThreadId', body, disposition: 'after_current', ...more } }) as Step

const canvas = (tool: string, input: Readonly<Record<string, unknown>>) => ({ call: `canvas_${tool}`, input }) as const
const refused = (tool: string, input: Readonly<Record<string, unknown>>) => ({ ...canvas(tool, input), refused: true }) as const
const done = { say: 'Done.' } as const

const BOARDS = JSON.stringify({
  pages: [
    {
      name: 'Checkout',
      boards: [
        { name: 'Desktop', file: './desktop.html', width: 1440, height: 900 },
        { name: 'Phone', file: 'phone.html', width: 390, height: 844 },
      ],
    },
  ],
})

/** What agents draw for the person to look at and iterate on, and what the person says of it. */
export const canvases: ReadonlyArray<Scenario> = [
  {
    name: 'a canvas a coordinator publishes, changes, is refused, opens and archives, as its copy and its versions have it',
    seed: 'opened',
    folders: books,
    turns: {
      coordinator: [
        [
          refused('publish', { name: 'flow' }),
          refused('publish', {}),
          refused('publish', { name: 'Flow' }),
          refused('publish', { name: 'flow', from: 'other' }),
          refused('publish', { name: 'flow', group: 'Two words' }),
          refused('publish', { name: 'flow', open: 'yes' }),
          refused('publish', { name: 'flow', title: 'long '.repeat(30) }),
          refused('get', { name: 'flow' }),
          refused('open', { name: 'flow' }),
          refused('archive', { name: 'flow' }),
          refused('resolve', { name: 'flow', comments: [] }),
          done,
        ],
        [
          refused('publish', { name: 'flow', entry: 'missing.md' }),
          refused('publish', { name: 'flow', entry: 'notes.txt' }),
          refused('publish', { name: 'flow' }),
          canvas('publish', { name: 'flow', entry: 'flow.md', note: ' The first ', group: 'flows' }),
          canvas('publish', { name: 'flow' }),
          canvas('publish', { name: 'flow', title: 'How it flows', open: false }),
          canvas('list', {}),
          done,
        ],
        [
          canvas('publish', { name: 'flow', note: 'Tighter' }),
          canvas('get', { name: 'flow' }),
          canvas('get', { name: 'flow', version: 1 }),
          refused('get', { name: 'flow', version: 9 }),
          refused('get', { name: 'flow', version: 1.5 }),
          canvas('open', { name: 'flow', version: 2 }),
          refused('open', { name: 'flow', version: 7 }),
          done,
        ],
        // Its copy is of the first version now, with an edit: the latest goes beside it, and what is published from there goes on.
        [
          refused('publish', { name: 'flow' }),
          refused('publish', { name: 'flow' }),
          canvas('publish', { name: 'flow', from: 'flow@3' }),
          canvas('publish', { name: 'flow', from: 'flow@3', title: 'Flowing', group: 'other' }),
          canvas('get', { name: 'flow' }),
          canvas('get', { name: 'flow', version: 3 }),
          canvas('list', {}),
          done,
        ],
        [
          canvas('archive', { name: 'flow' }),
          canvas('archive', { name: 'flow' }),
          canvas('list', { archived: true }),
          canvas('publish', { name: 'flow', base: 4 }),
          canvas('read', { name: 'flow' }),
          done,
        ],
      ],
    },
    steps: [
      ...open,
      says('Draw the flow.'),
      goesBy,
      writes({ 'flow/flow.md': '# The flow\n', 'flow/notes.txt': 'Notes\n', 'flow/deep/dot.gif': DOT }),
      says('Publish it.'),
      goesBy,
      { call: 'ListCanvases', with: { projectId: '$books.id' }, keep: 'canvases' },
      { call: 'ReadCanvasText', with: { canvasId: '$canvases.0.id', version: 1 } },
      // Its file a piece at a time, and none past its end or of a version it hasn't.
      { call: 'ReadCanvasPiece', with: { canvasId: '$canvases.0.id', number: 1, offset: 0, length: 5 }, keep: 'piece' },
      { call: 'ReadCanvasPiece', with: { canvasId: '$canvases.0.id', number: 1, offset: 5, length: 100, version: '$piece.version' } },
      { call: 'ReadCanvasPiece', with: { canvasId: '$canvases.0.id', number: 1, offset: 999, length: 5 }, either: true },
      { call: 'ReadCanvasPiece', with: { canvasId: '$canvases.0.id', number: 9, offset: 0, length: 5 }, refused: true },
      writes({ 'flow/flow.md': '# The flow, again\n' }),
      says('Tighten it.'),
      goesBy,
      writes({ 'flow/flow.md': '# Mine\n' }),
      says('Again.'),
      goesBy,
      writes({ 'flow/flow.md': '# Back\n' }),
      says('Put it away, and bring it back.'),
      goesBy,
      { call: 'GetCanvas', with: { canvasId: '$canvases.0.id' } },
      { call: 'DeleteCanvas', with: { canvasId: '$canvases.0.id' }, command: 'deleted' },
      { call: 'DeleteCanvas', with: { canvasId: '$canvases.0.id' }, command: 'deleted' },
      { call: 'DeleteCanvas', with: { canvasId: 'cnv_missing' } },
      { call: 'ListCanvases', with: { projectId: '$books.id' } },
    ],
  },
  {
    name: 'a canvas of boards, refused as its canvas.json says less than it must, and one a link leads out of',
    seed: 'opened',
    folders: { ...books, apart: { files: { 'secret.md': 'Apart\n' }, links: { inside: 'secret.md' } } },
    turns: {
      coordinator: [
        [done],
        [
          refused('publish', { name: 'boards' }),
          refused('publish', { name: 'empty' }),
          refused('publish', { name: 'linked' }),
          refused('publish', { name: 'own' }),
          refused('publish', { name: 'file' }),
          refused('look', { name: 'nothing' }),
          refused('look', { name: 'nothing', version: 1 }),
          refused('look', { name: 'boards' }),
          done,
        ],
        [
          canvas('publish', { name: 'boards', title: 'Checkout' }),
          refused('look', { name: 'boards', board: 'Tablet' }),
          refused('look', { name: 'boards', page: 'Basket', version: 1 }),
          refused('look', { name: 'boards', version: 2 }),
          refused('look', { name: 'boards', file: './tablet.html' }),
          refused('look', { name: 'boards', width: 12 }),
          done,
        ],
      ],
    },
    steps: [
      ...open,
      says('Hello.'),
      goesBy,
      writes({
        'boards/canvas.json': BOARDS,
        'boards/desktop.html': '<p>Pay</p>\n',
        'empty/deep/': '',
        'own/.althar/x.md': 'x\n',
        file: 'x\n',
      }),
      { byHand: [{ move: '$made.apart', to: `${at}/linked` }] },
      says('Draw the checkout.'),
      goesBy,
      writes({ 'boards/phone.html': '<p>Pay</p>\n' }),
      says('Now it has both.'),
      goesBy,
      { call: 'ListCanvases', with: { projectId: '$books.id' } },
    ],
  },
  {
    name: 'comments on a canvas, sent with a message, answered by the version that answers them',
    seed: 'opened',
    folders: books,
    turns: {
      coordinator: [
        [done],
        [canvas('publish', { name: 'flow' }), done],
        [
          canvas('read', { name: 'flow' }),
          canvas('get', { name: 'flow' }),
          refused('resolve', { name: 'flow', comments: ['ccm_1'] }),
          refused('resolve', { name: 'flow', comments: [`ccm_${'0'.repeat(32)}`] }),
          refused('resolve', { name: 'flow', comments: ['$detail.comments.0.id'], version: 4 }),
          canvas('resolve', { name: 'flow', comments: ['$detail.comments.0.id'], note: 'Shipped first.' }),
          canvas('read', { name: 'flow' }),
          done,
        ],
      ],
    },
    steps: [
      ...open,
      says('Hello.'),
      goesBy,
      writes({ 'flow/index.md': '# The flow\n\nPay, then ship.\n' }),
      says('Publish it.'),
      goesBy,
      { call: 'ListCanvases', with: { projectId: '$books.id' }, keep: 'canvases' },
      says('Ship first?', {
        canvasComments: [
          {
            canvasId: '$canvases.0.id',
            version: 1,
            anchor: { kind: 'passage', text: 'Pay, then ship.', heading: 'The flow' },
            body: 'The other\nway round',
          },
          { canvasId: '$canvases.0.id', version: 1, anchor: { kind: 'whole' }, body: 'Shorter' },
        ],
      }),
      { call: 'GetCanvas', with: { canvasId: '$canvases.0.id' }, keep: 'detail' },
      goesBy,
      { call: 'GetCanvas', with: { canvasId: '$canvases.0.id' } },
    ],
  },
  {
    name: 'a canvas saved straight to a repository’s default branch, each version after it too, over nothing anyone else wrote there',
    seed: 'opened',
    folders: {
      books: {},
      'books/ledger': { git: 'committed', files: { 'designs/old.md': 'Old\n' }, remotes: { origin: '../../store' } },
      store: { git: 'started' },
    },
    turns: {
      coordinator: [[done], ...Array.from({ length: 4 }, () => [canvas('publish', { name: 'flow' }), done])],
    },
    steps: [
      ...open,
      // What is pushed there is on the branch it is on.
      { byHand: [{ git: ['config', 'core.bare', 'true'], at: '$made.store' }] },
      { call: 'GetRepositories', with: { projectId: '$books.id' }, keep: 'all' },
      { call: 'GetArtifactsPlace', with: { projectId: '$books.id' } },
      { call: 'GetArtifactsPlace', with: { projectId: 'proj_missing' }, refused: true },
      says('Hello.'),
      goesBy,
      writes({ 'flow/index.md': '# The flow\n', 'flow/deep/dot.gif': DOT }),
      says('Publish it.'),
      goesBy,
      { call: 'ListCanvases', with: { projectId: '$books.id' }, keep: 'canvases' },
      saves({ path: '../out/' }, true),
      saves({ path: '' }, true),
      saves({ repositoryId: 'repo_missing' }, true),
      saves({ canvasId: 'cnv_missing' }, true),
      // No commit there yet, and no host to say which branch it starts on.
      saves({ follow: true }),
      ...settles('failed', 1),
      { byHand: [{ git: ['push', '-q', 'origin', 'main'], at: '$made.books/ledger' }] },
      saves({ follow: true }),
      ...settles('saved', 2),
      { call: 'GetArtifactsPlace', with: { projectId: '$books.id' } },
      { call: 'ListRepositoryFolders', with: { projectId: '$books.id', repositoryId: '$all.0.id' } },
      writes({ 'flow/index.md': '# The flow, again\n', 'flow/more.md': 'More\n' }),
      says('Tighten it.'),
      goesBy,
      ...settles('saved', 3),
      // Someone writes in what Althar saved, and beside it.
      { byHand: theirs({ 'design/flow/index.md': 'Mine now\n', 'design/flow/theirs.md': 'Theirs\n' }) },
      writes({ 'flow/index.md': '# The flow, once more\n' }),
      says('Again.'),
      goesBy,
      ...settles('failed', 3),
      { byHand: theirs({ 'design/flow/index.md': '# The flow, again\n' }) },
      saves({ follow: true }),
      ...settles('saved', 4),
      writes({ 'flow/theirs.md': 'A name of theirs\n' }),
      says('And a file of their name.'),
      goesBy,
      ...settles('failed', 4),
      // On no host Althar knows, there is no pull request to open.
      saves({ how: 'pr' }),
      ...settles('failed', 4),
      { call: 'StopSavingCanvas', with: { canvasId: '$canvases.0.id' }, command: 'stopped' },
      { call: 'StopSavingCanvas', with: { canvasId: '$canvases.0.id' }, command: 'stopped' },
      { call: 'StopSavingCanvas', with: { canvasId: 'cnv_missing' }, refused: true },
      { call: 'GetCanvas', with: { canvasId: '$canvases.0.id' } },
      // Where something is already, then a folder of its own, which is the project's place from now on.
      saves({ path: 'designs/' }),
      ...settles('failed', 4),
      saves({ path: 'docs/drawn/flow/', makeHome: true }),
      ...settles('saved', 5),
      { call: 'GetArtifactsPlace', with: { projectId: '$books.id' } },
      { call: 'ListRepositoryFolders', with: { projectId: '$books.id', repositoryId: '$all.0.id' } },
      { byHand: [{ git: ['remote', 'remove', 'origin'], at: '$made.books/ledger' }] },
      saves({}),
      ...settles('failed', 4),
      { call: 'DeleteCanvas', with: { canvasId: '$canvases.0.id' } },
      { call: 'GetCanvas', with: { canvasId: '$canvases.0.id' }, refused: true },
    ],
  },
  {
    name: 'a canvas saved in a pull request of its own, which its next versions go on in, until it merges',
    seed: 'opened',
    folders: hosted,
    turns: {
      coordinator: [[done], ...Array.from({ length: 3 }, () => [canvas('publish', { name: 'flow' }), done])],
    },
    steps: [
      { call: 'SetCoAuthor', with: { on: false } },
      { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
      { watch: ['$books.coordinatorThreadId'] },
      { byHand: [...started] },
      { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' },
      { call: 'GetRepositories', with: { projectId: '$books.id' }, keep: 'all' },
      says('Hello.'),
      goesBy,
      writes({ 'flow/index.md': '# The flow\n' }, '$worktrees/api/.coordinator/.althar/canvases'),
      says('Publish it.'),
      goesBy,
      { call: 'ListCanvases', with: { projectId: '$books.id' }, keep: 'canvases' },
      // Pushed, and its host's answer lost, so nobody knows whether it opened it; then refused, for certain.
      { host: [{ act: 'fail', method: 'openChange', reason: 'unreachable' }] },
      saves({ how: 'pr', follow: true }),
      ...settles('failed', 1),
      { host: [{ act: 'fail', method: 'openChange', reason: 'rejected' }] },
      saves({ how: 'pr', follow: true }),
      ...settles('failed', 1),
      saves({ how: 'pr', follow: true }),
      ...settles('saved', 2),
      writes({ 'flow/index.md': '# The flow, again\n' }, '$worktrees/api/.coordinator/.althar/canvases'),
      says('Tighten it.'),
      goesBy,
      ...settles('saved', 3),
      { host: [{ act: 'merge', number: 1 }] },
      writes({ 'flow/index.md': '# The flow, once more\n' }, '$worktrees/api/.coordinator/.althar/canvases'),
      says('Once more.'),
      goesBy,
      ...settles('saved', 4),
      { call: 'GetArtifactsPlace', with: { projectId: '$books.id' } },
    ],
  },
  {
    name: 'a save of a canvas that Althar’s stop cut short, gone on with as it next starts',
    seed: 'opened',
    folders: hosted,
    turns: { coordinator: [[done], [canvas('publish', { name: 'flow' }), done]] },
    steps: [
      { call: 'SetCoAuthor', with: { on: false } },
      { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
      { byHand: [...started] },
      { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' },
      { call: 'GetRepositories', with: { projectId: '$books.id' }, keep: 'all' },
      says('Hello.'),
      goesBy,
      writes({ 'flow/index.md': '# The flow\n' }, '$worktrees/api/.coordinator/.althar/canvases'),
      says('Publish it.'),
      goesBy,
      { call: 'ListCanvases', with: { projectId: '$books.id' }, keep: 'canvases' },
      saves({}),
      ...settles('saved', 2),
      // As it stood when Althar stopped in the middle of the next.
      { beside: [{ last: 'canvas_saves', set: { state: 'saving', next_version: 1, path: 'docs/flow/' } }] },
      { relaunch: 'crash' },
      ...settles('saved', 2),
    ],
  },
]
