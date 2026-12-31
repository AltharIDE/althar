import { existsSync, readdirSync, readFileSync, truncateSync } from 'node:fs'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { SCREENSHOT_PNG } from '@althar/provider-adapters/testing'
import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'
import { afterAll } from 'vitest'

import {
  builtAsk,
  type EvidenceGiven,
  evidenceFiles,
  evidenceForReview,
  findComputerCapture,
  keepEvidence,
  keepShown,
  type PictureGiven,
  readEvidence,
  readShown,
  saysNothing,
  unverifiedOf,
} from '../../../src/store/artifacts/evidence'
import { PICTURE_KEPT } from '../../../src/store/artifacts/handed'
import type { ToolRefused } from '../../../src/kit/errors/toolErrors'
import { BASE, itemRow, idOf, overStore, placed, PROJECT, row, at, THREAD } from '../../support/storeVectors'

/*
 * What a lead shows of its work: what each piece is kept as, and what it is told of one that can't be, for the Rust that keeps
 * it to do the same (apps/runtime/crates/store/src/evidence/handing.rs).
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/store/tests/vectors/evidence.json', import.meta.url))
// The paths of the cases are Unix's.
if (process.platform !== 'win32') afterAll(kept)

const GIF = Buffer.from('GIF89a\x01\x00\x01\x00', 'latin1').toString('base64')
const WORDS = Buffer.from('not a picture').toString('base64')

const FILES = {
  'one/shot.png': SCREENSHOT_PNG,
  'one/shots/After it.PNG': SCREENSHOT_PNG,
  'one/named.gif': SCREENSHOT_PNG,
  'one/words.png': WORDS,
  'one/words.txt': WORDS,
  'one/folder.png/inside.png': SCREENSHOT_PNG,
  'one/large.png': SCREENSHOT_PNG,
  'two/shot.png': SCREENSHOT_PNG,
  'two/moves.gif': GIF,
  'elsewhere/shot.png': SCREENSHOT_PNG,
}

/** A picture of the computer's screen an agent took in this task, whose bytes the store has not, and one of no computer. */
const SEED = [
  ...BASE,
  itemRow(1, 'pictures', { source: 'computer', pictures: [] }),
  itemRow(2, 'pictures', { pictures: [] }),
  ...[1, 2].flatMap((n) => [
    row('artifacts', {
      id: idOf('art', n),
      project_id: PROJECT,
      sha256: `${n}`.repeat(64),
      size: 10,
      media_type: 'image/png',
      kind: 'image',
      sensitivity: 'may_contain_secrets',
      created_at: at(),
    }),
    row('artifact_links', {
      project_id: PROJECT,
      artifact_id: idOf('art', n),
      subject_type: 'thread_item',
      subject_id: idOf('item', n),
      role: 'image',
      created_at: at(),
    }),
  ]),
]

const shot = (path: string | undefined, more: Partial<EvidenceGiven> = {}): EvidenceGiven => ({
  kind: 'screenshot',
  caption: 'The page',
  ...(path === undefined ? {} : { path }),
  ...more,
})

const EVIDENCE: Readonly<Record<string, ReadonlyArray<EvidenceGiven>>> = {
  none: [],
  'each kind': [
    shot(' shot.png ', { caption: '  The page  ', view: ' A1 ', before: true }),
    shot('$FOLDER/two/moves.gif', { kind: 'recording', option: true, view: '  ' }),
    { kind: 'command', caption: 'Built', command: ' bun run build ', exit_code: 0, output: '' },
    { kind: 'test_run', caption: 'Tests', command: 'bun test', exit_code: 1, output: 'one failed\n', view: 'A1', option: true },
    { kind: 'response', caption: 'It answered', text: '{"ok":true}' },
    { kind: 'log', caption: 'It started', output: 'Listening\n', text: 'Listening\n' },
    { kind: 'note', caption: 'Why', text: 'As it was slow.' },
  ],
  'a name in the second folder': [shot('moves.gif', { kind: 'recording' }), shot('shots/After it.PNG')],
  'notes that say nothing': [
    { kind: 'note', caption: 'Nothing to show', text: 'It only answers a question.' },
    { kind: 'note', caption: 'There was no evidence worth keeping to check here.' },
    { kind: 'note', caption: "There's nothing left to test", text: '‹x×281›' },
    { kind: 'note', caption: 'Nothing changed.' },
    { kind: 'log', caption: 'Nothing to show', text: 'x' },
  ],
  'a picture too large': [shot('large.png')],
  'long outputs': [
    { kind: 'command', caption: 'Lines', command: 'x', exit_code: 0, output: '‹a line of it\n×2000›the last' },
    { kind: 'command', caption: 'A line', command: 'x', exit_code: 0, output: '‹é×12001›' },
    { kind: 'command', caption: 'Ends', command: 'x', exit_code: 0, output: '‹a×20000›\n' },
    { kind: 'command', caption: 'Fits', command: 'x', exit_code: 0, output: '‹a\n×6000›' },
  ],
  'too many': Array.from({ length: 25 }, () => ({ kind: 'note' as const, caption: 'One' })),
  'no caption': [
    { kind: 'note', caption: 'One' },
    { kind: 'note', caption: ' ' },
  ],
  'no path': [shot(undefined)],
  'a blank path': [shot(' ', { kind: 'recording' })],
  'not there': [shot('gone.png')],
  'outside its folders': [shot('$FOLDER/elsewhere/shot.png')],
  'out by dots': [shot('../elsewhere/shot.png')],
  'not a picture': [shot('words.txt')],
  'a folder': [shot('folder.png')],
  'a command unsaid': [{ kind: 'command', caption: 'Ran', command: ' ', exit_code: 0, output: '' }],
  'a run with no end': [{ kind: 'test_run', caption: 'Ran', command: 'bun test', output: '' }],
  'a command with no output': [{ kind: 'command', caption: 'Ran', command: 'ls', exit_code: 0 }],
  'a log of nothing': [{ kind: 'log', caption: 'It said', text: ' ', output: 'x' }],
  'a response of nothing': [{ kind: 'response', caption: 'It said' }],
  'a capture and a path': [shot('shot.png', { computer_capture: idOf('item', 1) })],
  'a capture that is a note': [{ kind: 'note', caption: 'x', computer_capture: idOf('item', 1) }],
  'a capture not kept': [shot(undefined, { computer_capture: idOf('item', 1) })],
  'a capture of no computer': [shot(undefined, { computer_capture: idOf('item', 2) })],
}

const SHOWN: Readonly<Record<string, { readonly pictures: ReadonlyArray<PictureGiven>; readonly where?: string }>> = {
  none: { pictures: [] },
  two: {
    pictures: [
      { path: 'shot.png', caption: ' The page ' },
      { path: 'moves.gif', caption: 'It moves' },
    ],
  },
  'too many': { pictures: Array.from({ length: 25 }, () => ({ path: 'shot.png', caption: 'One' })) },
  'no caption': { pictures: [{ path: 'shot.png', caption: '' }] },
  'no path': { pictures: [{ path: ' ', caption: 'x' }] },
  'not there': { pictures: [{ path: 'gone.png', caption: 'x' }], where: 'your copies of the project' },
  'too large': { pictures: [{ path: 'large.png', caption: 'x' }] },
  'not what its name says': { pictures: [{ path: 'named.gif', caption: 'x' }] },
  'no picture': { pictures: [{ path: 'words.png', caption: 'x' }] },
}

/** What a lead's reports showed, as its reviewer is given it: what it handed in each, or what an older Althar kept, as it is. */
interface Reported {
  readonly given?: ReadonlyArray<EvidenceGiven>
  readonly kept?: ReadonlyArray<unknown>
  readonly unverified?: ReadonlyArray<unknown>
}

const REPORTED: ReadonlyArray<Reported> = [
  {
    given: [
      ...(EVIDENCE['each kind'] ?? []),
      shot('shots/After it.PNG'),
      shot('large.png', { caption: 'The whole page' }),
      { kind: 'command', caption: 'Lines', command: 'x', exit_code: 2, output: '‹a line ``` of it\n×2000›the last' },
    ],
    unverified: ['Windows'],
  },
  { given: [{ kind: 'note', caption: 'Nothing else moved' }], unverified: ['', 'Not on Windows', 'Nor on macOS', 3] },
  {
    kept: [
      { kind: 'screenshot', caption: 'Gone', picture: { sha256: 'f'.repeat(64), name: null } },
      { kind: 'screenshot', caption: 'Too large', picture: { why: 'too_large', sha256: 'f'.repeat(64) }, text: 'said' },
      { kind: 'dance', caption: 'What is it?' },
      { kind: 'log', caption: '', text: 'x' },
      { kind: 'log', caption: 'It said', text: 'x', exit: null, dropped: 3 },
      'not a piece',
    ],
  },
]

const PLACE = { projectId: PROJECT as ProjectId, itemId: idOf('item', 9), folders: [] }

/** What a call was told where it was refused, else what it gave. */
const orRefused = <A, E, R>(call: Effect.Effect<A, E, R>) =>
  Effect.catch(call, (error) => Effect.succeed({ refused: (error as unknown as ToolRefused).message }))

const over = <A, E, R>(work: (folders: ReadonlyArray<string>, folder: string) => Effect.Effect<A, E, R>) =>
  overStore({ seed: SEED, files: FILES }, (folder) => {
    truncateSync(join(folder, 'one/large.png'), PICTURE_KEPT + 1)
    return orRefused(work([join(folder, 'one'), join(folder, 'two')], folder))
  })

describe('what a lead shows of its work', () => {
  // What every case stands on, said once.
  it('stands on a store and two folders', () => vector('store', { seed: SEED, files: FILES, large: 'one/large.png' }, null))

  for (const [name, given] of Object.entries(EVIDENCE))
    it.effect(`evidence: ${name}`, () =>
      Effect.gen(function* () {
        const done = yield* over((folders, folder) =>
          Effect.gen(function* () {
            const read = yield* readEvidence(placed(given, folder), folders, (id) => findComputerCapture(THREAD, id))
            const shown = read.filter((piece) => !saysNothing(piece.given))
            const files = evidenceFiles(read).map((file) => [file.worktree, file.file])
            return { files, kept: yield* keepEvidence(PLACE, shown) }
          }),
        )
        vector(`evidence: ${name}`, { given }, done)
      }),
    )

  for (const [name, { pictures, where }] of Object.entries(SHOWN))
    it.effect(`shown: ${name}`, () =>
      Effect.gen(function* () {
        const done = yield* over((folders) => Effect.flatMap(readShown(pictures, folders, where), (read) => keepShown(PLACE, read)))
        vector(`shown: ${name}`, { pictures, where: where ?? null }, done)
      }),
    )

  for (const [name, reports, away] of [
    ['none', [], false],
    ['nothing shown', [{ unverified: [] }], false],
    ['over its steps', REPORTED, false],
    ['on a worker', REPORTED, true],
  ] as const)
    it.effect(`for a reviewer: ${name}`, () =>
      Effect.gen(function* () {
        const done = yield* over((folders, folder) =>
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            for (const [index, report] of (reports as ReadonlyArray<Reported>).entries()) {
              const given = placed(report.given ?? [], folder)
              const read = yield* readEvidence(given, folders, (id) => findComputerCapture(THREAD, id))
              const evidence = [...(yield* keepEvidence({ ...PLACE, itemId: idOf('item', 20 + index) }, read)), ...(report.kept ?? [])]
              const content = {
                summary: 'Did it.',
                evidence,
                ...(report.unverified === undefined ? {} : { unverified: report.unverified }),
              }
              yield* sql.unsafe(itemRow(20 + index, 'step_result', content, { step: 'implement' }))
            }
            const into = join(folder, 'evidence')
            const said = yield* evidenceForReview(THREAD, into, away)
            const files = existsSync(into) ? readdirSync(into).toSorted() : []
            return { said, files: files.map((file) => [file, readFileSync(join(into, file)).toString('base64')]) }
          }),
        )
        vector(`for a reviewer: ${name}`, { reports, away }, done)
      }),
    )

  it.effect('from no folder at all', () =>
    Effect.gen(function* () {
      const none = yield* orRefused(readEvidence([shot('shot.png')], []))
      vector('evidence: from no folder', { given: [shot('shot.png')] }, none)
    }),
  )

  it('what it couldn’t show, and what it is asked for', () => {
    const lists = [[], [' a ', 'b', '', 'a'], [' ']]
    vector('unverified', lists, lists.map(unverifiedOf))
    vector('built', [false, true], [false, true].map(builtAsk))
  })
})
