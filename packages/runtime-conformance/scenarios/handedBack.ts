import { createHash } from 'node:crypto'

import type { Scenario } from '../src/index'
import { coordinator, goesBy, opened, said, type Step, works } from './turns'

const BOOKS = '$listed.projects.1.id'

/** A project of the scenario's own, its worktrees named as it is. */
const books = {
  books: {},
  'books/ledger': { git: 'committed', files: { 'src/one.ts': 'export {}\n' } },
} as const

/** One dot, as a PNG. */
const PICTURE = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
const digestOf = (bytes: Buffer | string) => createHash('sha256').update(bytes).digest('hex')

/** Where the task's folder is, and its repository's in it. */
const at = '$worktrees/books/round-it/ledger' as const

/** A page's rows and some more, a cell of several lines among them. */
const amounts = `\u{feff}day;amount;note\n${Array.from({ length: 450 }, (_, day) => `${day + 1};${day * 3},50;${day % 100 === 0 ? '"two\nlines; ""said"""' : 'ü'}`).join('\n')}\n`

const reads = (path: string, more: { readonly refused?: true } = {}): Step => ({
  call: 'ReadDocument',
  with: { threadId: '$task.threadId', path },
  ...more,
})

/** A table's first page, and how many rows it has. */
const table = (path: string, more: { readonly refused?: true } = {}): ReadonlyArray<Step> => [
  { call: 'ReadTable', with: { threadId: '$task.threadId', path }, ...more },
  { call: 'CountTableRows', with: { threadId: '$task.threadId', path }, ...more },
]

/** What a task's folder holds, as a window opens it, or as the commit kept of it does once it went. */
const all: ReadonlyArray<Step> = [
  reads('docs/plan.md'),
  reads('docs/../docs/plan.md'),
  reads(`${at}/docs/plan.md`),
  reads('docs/Empty.MDX'),
  reads('docs/long.md', { refused: true }),
  reads('docs/missing.md', { refused: true }),
  reads('docs', { refused: true }),
  reads('src/one.ts', { refused: true }),
  reads('../beside.md', { refused: true }),
  reads('folder.md', { refused: true }),
  { call: 'ReadTable', with: { threadId: '$task.threadId', path: 'amounts.csv' }, keep: 'page' },
  { call: 'ReadTable', with: { threadId: '$task.threadId', path: `${at}/amounts.csv`, after: '$page.next' }, keep: 'second' },
  { call: 'ReadTable', with: { threadId: '$task.threadId', path: 'amounts.csv', after: '$second.next' } },
  { call: 'CountTableRows', with: { threadId: '$task.threadId', path: 'amounts.csv' } },
  ...table('tabs.TSV'),
  ...table('empty.csv'),
  ...table('head.csv'),
  // Its first page reads, where a row past it doesn't.
  { call: 'ReadTable', with: { threadId: '$task.threadId', path: 'late.csv' } },
  { call: 'CountTableRows', with: { threadId: '$task.threadId', path: 'late.csv' }, refused: true },
  ...table('broken.csv', { refused: true }),
  ...table('missing.csv', { refused: true }),
  ...table('../beside.csv', { refused: true }),
  ...table('docs/plan.md', { refused: true }),
] as const

/** What agents hand back beside their words, read as the person opens it, and what Althar keeps on the disk. */
export const handedBack: ReadonlyArray<Scenario> = [
  {
    name: 'documents and tables read from a task’s folder, and from the commit kept of it once it went',
    seed: 'opened',
    folders: books,
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
      { call: 'CreateTask', with: { projectId: '$books.id', title: 'Round it', repositories: ['ledger'] }, keep: 'task' },
      {
        byHand: [
          { write: `${at}/docs/plan.md`, text: '# The plan\r\n\r\nRound it, “ü”.\n\n' },
          { write: `${at}/docs/Empty.MDX`, text: '' },
          { write: `${at}/docs/long.md`, text: 'long\n'.repeat(250_000) },
          { write: `${at}/folder.md/in.txt`, text: 'in\n' },
          { write: `${at}/amounts.csv`, text: amounts },
          { write: `${at}/tabs.TSV`, text: 'a\tb\r\n1\t"2\t3"\r\n' },
          { write: `${at}/empty.csv`, text: '' },
          { write: `${at}/head.csv`, text: 'only,a head' },
          { write: `${at}/late.csv`, text: `a,b\n${'1,2\n'.repeat(300)}"3,4\n` },
          { write: `${at}/broken.csv`, text: 'a,b\n1,2\n3,"4"5\n' },
          { write: '$worktrees/books/round-it/beside.md', text: 'Beside.\n' },
          { write: '$worktrees/books/round-it/beside.csv', text: 'a\n' },
        ],
      },
      ...all,
      {
        byHand: [
          { git: ['add', '.'], at },
          { git: ['commit', '-q', '-m', 'Round it'], at },
        ],
      },
      // Never committed, so it goes with the folder.
      { byHand: [{ write: `${at}/docs/late.md`, text: 'Late.\n' }] },
      reads('docs/late.md'),
      { call: 'AbandonTask', with: { taskId: '$task.id' } },
      // It, and what is beside the repository.
      { call: 'RemoveTaskFolder', with: { taskId: '$task.id', seen: { why: 'uncommitted', count: 3 } } },
      ...all,
      reads('docs/late.md', { refused: true }),
      // A coordinator hands back none, nor does a thread that isn't there.
      { call: 'ReadDocument', with: { threadId: '$books.coordinatorThreadId', path: 'docs/plan.md' }, refused: true },
      { call: 'ReadTable', with: { threadId: 'thr_missing', path: 'amounts.csv' }, refused: true },
      { call: 'CountTableRows', with: { threadId: 'thr_missing', path: 'amounts.csv' }, refused: true },
    ],
  },
  {
    name: 'a picture sent with a message, read by its digest, and nothing that is none',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'A dot.' }]] },
    steps: [
      ...opened,
      {
        call: 'Send',
        with: { threadId: coordinator, body: 'What is it?', disposition: 'after_current', images: [{ data: PICTURE, name: 'dot.png' }] },
      },
      goesBy,
      { call: 'ReadPicture', with: { digest: digestOf(Buffer.from(PICTURE, 'base64')) } },
      // Kept, and no picture: a version of the seed's canvas.
      { call: 'ListCanvases', with: { projectId: BOOKS }, keep: 'canvases' },
      { call: 'ReadPicture', with: { digest: '$canvases.0.latest.entrySha256' }, refused: true },
      { call: 'ReadPicture', with: { digest: digestOf('nothing kept') }, refused: true },
    ],
  },
  {
    name: 'an artifact whose chat draws it, among its project’s until it is stopped and given up',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          {
            call: 'start_artifact',
            input: { title: 'Statuses', request: 'Draw the statuses.', lead: { agent: 'codex', reason: 'A sketch.' } },
          },
          { say: 'It draws them.' },
        ],
      ],
      lead: [[{ say: 'Looking.' }, { steered: 'takes' }]],
    },
    steps: [
      ...opened,
      { call: 'ListArtifactsDrawing', with: { projectId: BOOKS } },
      said('Draw the statuses.'),
      works,
      { call: 'ListArtifactsDrawing', with: { projectId: BOOKS }, keep: 'drawing', during: true },
      { call: 'ListArtifactsDrawing', with: { projectId: '$listed.projects.0.id' }, during: true },
      { call: 'ListArtifactsDrawing', with: { projectId: 'proj_missing' }, during: true },
      { call: 'StopTask', with: { taskId: '$drawing.0.taskId' } },
      { call: 'ListArtifactsDrawing', with: { projectId: BOOKS } },
      { call: 'AbandonTask', with: { taskId: '$drawing.0.taskId' } },
      { call: 'ListArtifactsDrawing', with: { projectId: BOOKS } },
    ],
  },
  {
    name: 'what Althar’s places take on the disk, looked at, kept, and measured again',
    seed: 'opened',
    steps: [
      { call: 'GetStorageSize', with: { place: 'profile', refresh: false } },
      { call: 'GetStorageSize', with: { place: 'worktrees', refresh: false } },
      { call: 'GetStorageSize', with: { place: 'worktrees', refresh: true } },
      { call: 'GetStorageSize', with: { place: 'logs', refresh: false } },
      { call: 'GetStorageSize', with: { place: 'profile', refresh: false }, as: 'device', refused: true },
    ],
  },
]
