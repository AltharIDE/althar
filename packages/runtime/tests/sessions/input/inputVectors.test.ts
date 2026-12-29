import { createHash } from 'node:crypto'
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'

import type { SentFile, SentImage } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { SCREENSHOT_PNG } from '@althar/provider-adapters/testing'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { codeOf } from '../../../src/kit/errors/errorCodes'
import { checkFiles, copyFiles, filesForTurn, keepFiles, keptId, requestFilesForTurn } from '../../../src/sessions/input/sentFiles'
import { keepSent } from '../../../src/sessions/input/sentImages'
import { Artifacts } from '../../../src/store/artifacts/artifacts'
import { RuntimeConfig } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import { Folders } from '../../../src/workspace/projects/folders'
import { bindingRow, folderRow, INSTANCE, makeRepository, type Made } from '../../support/sessionSeeds'
import { at, BASE, COORDINATOR, idOf, overStore, placed, PROJECT, row, TASK, THREAD } from '../../support/storeVectors'

/*
 * The files and images the person sends with a message, checked, copied and linked for the turn that delivers them, over a
 * folder the case makes, for the Rust to do the same (apps/runtime/crates/sessions/tests/inputs.rs).
 */

const FILE = new URL('../../../../../apps/runtime/crates/sessions/tests/vectors/inputs.json', import.meta.url)

/** What was done, or how it was refused, as a client is told. */
const told = <A, E, R>(done: Effect.Effect<A, E, R>) =>
  Effect.match(done, {
    onSuccess: (value) => ({ value }) as unknown,
    onFailure: (error) => {
      const { _tag, kind, id } = error as { readonly _tag?: string; readonly kind?: string; readonly id?: string }
      return _tag === 'NotFound' ? { gone: [kind, id] } : { refused: codeOf(error) ?? String(error) }
    },
  })

/** Every file kept for messages in a folder, by its path in it, with its words where they are few. */
const keptIn = (folder: string): ReadonlyArray<readonly [path: string, words: string | number]> =>
  readdirSync(folder, { recursive: true, encoding: 'utf8' })
    .map((path) => join(folder, path))
    .filter((path) => path.includes('.althar') && statSync(path).isFile())
    .map((path) => [relative(folder, path), statSync(path).size > 100 ? statSync(path).size : readFileSync(path, 'utf8')] as const)
    .toSorted(([a], [b]) => (a < b ? -1 : 1))

/** The folder a message's copies are in is named at random: said by one name. */
const named = (value: unknown) =>
  JSON.parse(JSON.stringify(value).replaceAll(/attachments\/[0-9a-f]{12}\b/g, 'attachments/made')) as unknown

const fileRow = (input: number, position: number, name: string, path: string, more: Parameters<typeof row>[1] = {}) =>
  row('user_input_files', {
    project_id: PROJECT,
    user_input_id: idOf('input', input),
    position,
    name,
    kind: 'file',
    media_type: 'text/plain',
    bytes: 5,
    path,
    ...more,
  })
const requestRow = (position: number, input: number) =>
  row('task_request_inputs', { project_id: PROJECT, task_id: TASK, position, user_input_id: idOf('input', input) })

const ONE = [bindingRow(1), folderRow(1)]
const TWO = [...ONE, bindingRow(2), folderRow(2, { path: '$FOLDER/tree/site' })]
const DROPPED: Readonly<Record<string, ReadonlyArray<Made>>> = {
  app: [['write', 'README.md', 'Words']],
  drop: [
    ['write', 'a.txt', 'hello'],
    ['write', 'more/a.txt', 'again'],
    ['write', 'loud/A.TXT', 'loud'],
    ['write', 'pictures/one.png', 'x'],
    ['write', 'pictures/deep/two.png', 'yy'],
    ['link', 'pictures/link', '$FOLDER/drop/a.txt'],
    ['write', 'data.bin', 'x\u0000y'],
    ['write', 'none', ''],
  ],
}
const HUGE: ReadonlyArray<Made> = [
  ['sized', 'one.bin', String(40 * 1024 * 1024)],
  ['sized', 'two.bin', String(40 * 1024 * 1024)],
  ['sized', 'three.bin', String(40 * 1024 * 1024)],
  ['sized', 'over.bin', String(50 * 1024 * 1024 + 1)],
]

interface Case {
  readonly seed?: ReadonlyArray<string>
  readonly repositories?: Readonly<Record<string, ReadonlyArray<Made>>>
  readonly thread?: string
  /** Kept with a message: each a path dropped, a copy of before by its id, or a grant no one gave. */
  readonly files?: ReadonlyArray<{ readonly dropped: string } | { readonly kept: string } | { readonly grant: string }>
  /** What changes in the folders between the check and the copy. */
  readonly meanwhile?: Readonly<Record<string, ReadonlyArray<Made>>>
  /** The inputs a turn delivers. */
  readonly turn?: ReadonlyArray<string>
  /** Whether the task's request is linked, twice. */
  readonly request?: true
}

const dropped = (...paths: ReadonlyArray<string>) => paths.map((path) => ({ dropped: `$FOLDER/drop/${path}` }))
const KEPT = fileRow(1, 1, 'before.txt', '$FOLDER/drop/a.txt')

const CASES: Readonly<Record<string, Case>> = {
  'none sent': { seed: ONE, files: [] },
  'a file, for a task in one repository': { seed: ONE, files: dropped('a.txt') },
  'files of one name, a folder and others': {
    seed: ONE,
    files: dropped('a.txt', 'more/a.txt', 'loud/A.TXT', 'pictures', 'data.bin', 'none'),
  },
  'a file, for a task in several': {
    seed: TWO.map((one) => one.replace('$FOLDER/app', '$FOLDER/tree/app')),
    repositories: { ...DROPPED, 'tree/app': [['write', 'README.md', '']] },
    files: dropped('a.txt'),
  },
  'a file, for the coordinator': { thread: COORDINATOR, files: dropped('a.txt') },
  'a file, for a task with no folder': { files: dropped('a.txt') },
  'a file, for a task whose folder isn’t ready': { seed: [bindingRow(1), folderRow(1, { state: 'removed' })], files: dropped('a.txt') },
  'a file, for a task whose folder went': { seed: ONE, repositories: { drop: DROPPED.drop ?? [] }, files: dropped('a.txt') },
  'a file, for a task on another computer': { seed: [bindingRow(1), folderRow(1, { device_id: idOf('dev', 2) })], files: dropped('a.txt') },
  'a file, for no thread': { thread: idOf('thr', 9), files: dropped('a.txt') },
  'no file, for no thread': { thread: idOf('thr', 9), files: [] },
  'a grant no one gave': { seed: ONE, files: [{ grant: 'grant_none' }] },
  'a file that went': { seed: ONE, files: dropped('gone.txt') },
  'a file too large': { seed: ONE, repositories: { ...DROPPED, drop: HUGE }, files: dropped('over.bin') },
  'files too large together': { seed: ONE, repositories: { ...DROPPED, drop: HUGE }, files: dropped('one.bin', 'two.bin', 'three.bin') },
  'more than a message carries': { seed: ONE, files: dropped(...Array.from({ length: 11 }, () => 'a.txt')) },
  'one kept before': { seed: [...ONE, KEPT], files: [{ kept: `${idOf('input', 1)}:1` }] },
  'one kept before, and one new': { seed: [...ONE, KEPT], files: [{ kept: `${idOf('input', 1)}:1` }, ...dropped('a.txt')] },
  'a folder kept before': {
    seed: [...ONE, fileRow(1, 2, 'pictures', '$FOLDER/drop/pictures', { kind: 'folder', media_type: null, bytes: 3, entries: 2 })],
    files: [{ kept: `${idOf('input', 1)}:2` }],
  },
  'one kept before, its copy gone': {
    seed: [...ONE, fileRow(1, 1, 'before.txt', '$FOLDER/drop/gone.txt')],
    files: [{ kept: `${idOf('input', 1)}:1` }],
  },
  'one kept before, of nothing': { seed: ONE, files: [{ kept: 'odd' }] },
  'one grown since it was checked': {
    seed: ONE,
    files: dropped('a.txt', 'more/a.txt'),
    meanwhile: { drop: [['sized', 'more/a.txt', String(50 * 1024 * 1024 + 1)]] },
  },
  'one gone since it was checked': { seed: ONE, files: dropped('a.txt', 'more/a.txt'), meanwhile: { drop: [['remove', 'more/a.txt']] } },
  'grown together since they were checked': {
    seed: ONE,
    repositories: { ...DROPPED, drop: [...HUGE.slice(0, 2), ['write', 'three.bin', 'x']] },
    files: dropped('one.bin', 'two.bin', 'three.bin'),
    meanwhile: { drop: [['sized', 'three.bin', String(30 * 1024 * 1024)]] },
  },
  'a turn of no input': { turn: [] },
  'a turn of inputs with files': {
    seed: [
      KEPT,
      fileRow(1, 2, 'gone.txt', '$FOLDER/drop/gone.txt'),
      fileRow(1, 3, 'gone too.txt', '$FOLDER/drop/gone.txt'),
      fileRow(2, 1, 'pictures', '$FOLDER/drop/pictures', { kind: 'folder', media_type: null, bytes: 3, entries: 2 }),
      fileRow(2, 2, 'data.bin', '$FOLDER/drop/data.bin', { media_type: null, bytes: 3 }),
      fileRow(3, 1, 'not asked for.txt', '$FOLDER/drop/a.txt'),
    ],
    turn: [idOf('input', 2), idOf('input', 1), idOf('input', 4)],
  },
  'a request of no files': { seed: ONE, request: true },
  'a request with files': {
    seed: [
      ...ONE,
      fileRow(1, 1, 'a.txt', '$FOLDER/drop/a.txt'),
      fileRow(1, 2, 'gone.txt', '$FOLDER/drop/gone.txt'),
      fileRow(2, 1, 'a.txt', '$FOLDER/drop/more/a.txt'),
      fileRow(2, 2, 'pictures', '$FOLDER/drop/pictures', { kind: 'folder', media_type: null, bytes: 3, entries: 2 }),
      requestRow(1, 2),
      requestRow(2, 1),
    ],
    request: true,
  },
  'a request with files, for a task with no folder': {
    seed: [fileRow(1, 1, 'a.txt', '$FOLDER/drop/a.txt'), requestRow(1, 1)],
    request: true,
  },
}

type Services = Artifacts | Folders | Instance | RuntimeConfig

describe.skipIf(process.platform === 'win32')('what the person sends with a message', () => {
  const { kept, vector } = vectors(FILE)
  afterAll(kept)

  const over = <A, E, R>(seed: ReadonlyArray<string>, work: (folder: string) => Effect.Effect<A, E, R>) =>
    Effect.suspend(() => {
      // A path a seed gives is in the case's folder, known only once it is made.
      const makes = (folder: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* sql.unsafe('PRAGMA foreign_keys = OFF')
          for (const statement of placed(seed, folder)) yield* sql.unsafe(statement)
          const config = yield* RuntimeConfig
          return yield* work(folder).pipe(
            Effect.provideService(RuntimeConfig, { ...config, worktreeRoot: join(folder, 'trees') }),
            Effect.provideService(Instance, INSTANCE),
            Effect.provide(Folders.layer),
          )
        })
      return overStore({ seed: BASE }, makes)
    })

  for (const [name, one] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const { seed = [], repositories = DROPPED, thread = THREAD, files, meanwhile, turn, request } = one
        const done = yield* over(seed, (folder) => {
          for (const [path, steps] of Object.entries(repositories)) makeRepository(join(folder, path), steps)
          const sends = Effect.gen(function* () {
            const folders = yield* Folders
            const sent: Array<SentFile> = []
            for (const file of files ?? [])
              sent.push('dropped' in file ? { grant: yield* folders.allow(placed(file.dropped, folder)) } : file)
            if (meanwhile === undefined) return yield* keepFiles(thread, sent)
            const checked = yield* checkFiles(thread, sent)
            for (const [path, steps] of Object.entries(meanwhile)) makeRepository(join(folder, path), steps)
            return yield* copyFiles(thread, checked)
          })
          const turns = Effect.map(filesForTurn(turn ?? []), (found) => ({
            files: Object.fromEntries(found.files),
            gone: Object.fromEntries(found.gone),
          }))
          // Its files are copied once: a second turn links the same.
          const requested = Effect.all([requestFilesForTurn(THREAD, TASK), requestFilesForTurn(THREAD, TASK)])
          const work = (
            files !== undefined ? sends : turn !== undefined ? turns : request === true ? requested : Effect.void
          ) as Effect.Effect<unknown, unknown, Services>
          return Effect.map(told(work), (said) => named({ done: said, kept: keptIn(folder) }))
        })
        vector(name, { does: 'files', repositories, thread, ...one, seed }, done)
      }),
    )

  it('names a copy by its input and its place in it', () =>
    vector('a copy’s id', { does: 'id', input: idOf('input', 1), position: 3 }, keptId(idOf('input', 1), 3)))

  const PNG = Buffer.from(SCREENSHOT_PNG, 'base64')
  const digestOf = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex')
  const digest = digestOf(PNG)
  /** A PNG by its first bytes, larger than a message carries. */
  const LARGE = 'iVBORw0KGgoA‹AAAA×1747627›'
  const pictureRow = (sha256: string, more: Parameters<typeof row>[1] = {}) =>
    row('artifacts', {
      id: idOf('art', 1),
      project_id: PROJECT,
      sha256,
      size: PNG.length,
      media_type: 'image/png',
      kind: 'image',
      created_at: at(-10),
      ...more,
    })
  const data = (bytes: string) => Buffer.from(bytes, 'latin1').toString('base64')
  interface Images {
    readonly images: ReadonlyArray<SentImage>
    readonly seed?: ReadonlyArray<string>
    /** Kept in the store before, in base64. */
    readonly before?: string
    /** Nothing can be kept. */
    readonly blocked?: true
  }
  const IMAGES: Readonly<Record<string, Images>> = {
    none: { images: [] },
    'a picture': { images: [{ data: SCREENSHOT_PNG, name: '  shot.png ' }] },
    'pictures in their order': {
      images: [
        { data: data('GIF89a'), name: 'short.gif' },
        { data: data('GIF89a\u0010\u0000\u0020\u0000'), name: null },
        { data: SCREENSHOT_PNG, name: `${'n'.repeat(250)}.png` },
      ],
    },
    'more than a message carries': { images: Array.from({ length: 11 }, () => ({ data: SCREENSHOT_PNG, name: 'shot.png' })) },
    'no picture': { images: [{ data: data('Words'), name: 'words.txt' }] },
    'no picture, of no name': { images: [{ data: data('Words'), name: ' ' }] },
    'one too large': { images: [{ data: '‹AAAA×1747627›', name: 'large.png' }] },
    'one kept before': { images: [{ digest, name: 'shot.png' }], seed: [pictureRow(digest)], before: SCREENSHOT_PNG },
    'one kept before, of another project': {
      images: [{ digest, name: 'shot.png' }],
      seed: [pictureRow(digest, { project_id: idOf('proj', 2) })],
      before: SCREENSHOT_PNG,
    },
    'one kept before, no picture': {
      images: [{ digest, name: null }],
      seed: [pictureRow(digest, { kind: 'log' })],
      before: SCREENSHOT_PNG,
    },
    'one kept before, gone': { images: [{ digest, name: 'shot.png' }], seed: [pictureRow(digest)] },
    'one kept before, larger than a message carries': {
      images: [{ digest: digestOf(Buffer.from(placed(LARGE), 'base64')), name: 'large.png' }],
      seed: [pictureRow(digestOf(Buffer.from(placed(LARGE), 'base64')))],
      before: LARGE,
    },
    'one with nowhere to be kept': { images: [{ data: SCREENSHOT_PNG, name: 'shot.png' }], blocked: true },
  }
  for (const [name, { images, seed = [], before, blocked }] of Object.entries(IMAGES))
    it.effect(`images: ${name}`, () =>
      Effect.gen(function* () {
        const done = yield* over(seed, (folder) =>
          Effect.gen(function* () {
            if (blocked === true) writeFileSync(join(folder, '..', 'artifacts'), '')
            if (before !== undefined) yield* (yield* Artifacts).put(new Uint8Array(Buffer.from(placed(before), 'base64')))
            return yield* told(keepSent(PROJECT as ProjectId, placed(images)))
          }),
        )
        vector(`images: ${name}`, { does: 'images', seed, images, before, blocked }, done)
      }),
    )
})
