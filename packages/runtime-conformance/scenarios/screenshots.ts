import { createHash } from 'node:crypto'

import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { at, atWork, commits, folders, models, ran, reached, started } from './pushes'

type Step = Scenario['steps'][number]

/** One dot, as a PNG, and as a GIF whose every byte is a letter's. */
const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
const GIF = Buffer.from('GIF89a\x01\x00\x01\x00\x00\x00\x00;').toString('base64')

const picture = (data: string, mediaType: string, name: string | null) => {
  const bytes = Buffer.from(data, 'base64')
  return { sha256: createHash('sha256').update(bytes).digest('hex'), mediaType, bytes: bytes.byteLength, width: 1, height: 1, name }
}
const PNG_SHOWN = picture(PNG, 'image/png', 'the ledger.png')
const GIF_SHOWN = picture(GIF, 'image/gif', null)

const task = { taskId: '$task.id' }
const pullRequest = { ...task, url: 'https://github.test/kestrel/api/pull/1' }
const posts = (leftOut: ReadonlyArray<string>) => ({ call: 'PostScreenshots', with: { ...pullRequest, leftOut } }) as const

/** What its lead reported it shows, a report after another. */
const reported = (
  n: number,
  evidence: ReadonlyArray<Readonly<Record<string, unknown>>>,
  more: Readonly<Record<string, unknown>> = {},
): Put => ({
  into: 'thread_items',
  row: {
    id: `item_${String(n).repeat(32)}`,
    project_id: '$project.id',
    thread_id: '$task.threadId',
    sequence: 1_000 * n,
    kind: 'step_result',
    content: { step: 'implement', summary: 'It retries.', evidence, ...more },
    created_at: at,
  },
})
const shot = (caption: string, shown: ReturnType<typeof picture>, more: Readonly<Record<string, unknown>> = {}) => ({
  kind: 'screenshot',
  caption,
  picture: { artifactId: `art_${'1'.repeat(32)}`, ...shown },
  ...more,
})

/** How its card and its thread say they stand. */
const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' } },
  { call: 'GetBoard', with: { projectId: '$project.id' } },
]
const turn: Step = { do: 'advance', ms: 30_000 }

/**
 * The tables what was sent is kept in: not the feed's own, as what is sent beside an answer names the command it is of or not by
 * which ends first.
 */
const sent = [
  'artifact_links',
  'artifacts',
  'external_links',
  'mutation_receipts',
  'observations',
  'policies',
  'projects',
  'record_events',
  'tasks',
  'thread_items',
  'threads',
].map((table) => `database › ${table} `)

/** Its pull request open, both pictures kept in the store as the person sends them. */
const opened: ReadonlyArray<Step> = [
  ...atWork,
  { byHand: [...started, reached, ...commits('a.txt', 'one')] },
  models,
  { beside: ran },
  { call: 'OpenChange', with: task },
  {
    call: 'Send',
    with: {
      threadId: '$task.threadId',
      body: 'As these.',
      disposition: 'after_current',
      images: [
        { data: PNG, name: 'one.png' },
        { data: GIF, name: 'two.gif' },
      ],
    },
  },
  { call: 'TakeBack', with: { itemId: '$last.said' } },
]

/** A task's screenshots in a comment on its pull request (ADR-077), and a review bot trusted from what it said there. */
export const screenshots: ReadonlyArray<Scenario> = [
  {
    name: 'a task’s screenshots posted by the person, views left out, and the comment that follows them from then on',
    seed: 'fresh',
    folders,
    steps: [
      ...opened,
      { ...posts([]), refused: true },
      {
        beside: [
          reported(1, [
            shot('A1 · The ledger', PNG_SHOWN),
            shot('A1 · As it was', GIF_SHOWN, { before: true }),
            shot('The rounded <total>', GIF_SHOWN),
            shot('C1 · Gone', { ...PNG_SHOWN, sha256: '0'.repeat(64) }),
          ]),
        ],
      },
      { call: 'PostScreenshots', with: { ...pullRequest, url: 'https://github.test/kestrel/api/pull/9', leftOut: [] }, refused: true },
      { host: [{ act: 'fail', method: 'uploadPicture', reason: 'unreachable', message: 'No answer.' }] },
      { ...posts([]), refused: true },
      ...looked,
      { ...posts([]), refused: true },
      ...looked,
      { ...posts(['C1']), command: 'posted' },
      { ...posts(['C1']), command: 'posted' },
      ...looked,
      turn,
      // One taken again and one gone: the comment follows.
      { beside: [reported(2, [shot('A1 · The ledger', GIF_SHOWN)], { gallery: { mode: 'patch', remove: ['C1'], invalidate: [] } })] },
      turn,
      ...looked,
      // Someone deleted it.
      { host: [{ act: 'fail', method: 'editComment', reason: 'not_found', status: 404 }] },
      posts([]),
      ...looked,
      { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown' },
      { host: [{ act: 'fail', method: 'editComment', reason: 'forbidden', message: 'Only its author edits a comment.' }] },
      { ...posts(['A1:before']), refused: true },
      ...looked,
      // Everything it showed is gone.
      { beside: [reported(3, [], { gallery: { mode: 'replace', remove: [], invalidate: [] } })] },
      turn,
      ...looked,
      { ...posts([]), refused: true },
      // And whoever reviewed since it was last written hears that it changed.
      { beside: [reported(4, [shot('A1 · The ledger', PNG_SHOWN)])] },
      posts([]),
      { host: [{ act: 'review', number: 1, author: 'mara', verdict: 'commented', body: 'Is it rounded?' }] },
      { beside: [reported(5, [shot('A1 · The ledger', GIF_SHOWN)])] },
      turn,
      ...looked,
    ],
  },
  {
    name: 'a project whose rules post its tasks’ screenshots: at once, and again a while after a try that failed',
    seed: 'fresh',
    folders,
    compared: ['answers', 'disk', ...sent],
    steps: [
      ...opened,
      { beside: [reported(1, [shot('A1 · The ledger', PNG_SHOWN), shot('B1 · The tax', GIF_SHOWN)])] },
      turn,
      { host: [{ act: 'fail', method: 'uploadPicture', reason: 'rejected', status: 413, message: 'Too large.' }] },
      { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 2, postScreenshots: true } },
      // Sent apart from the answer, so what the feed says of it comes when it comes.
      turn,
      ...looked,
      { host: [{ act: 'fail', method: 'uploadPicture', reason: 'unreachable', message: 'No answer.' }] },
      { beside: [reported(2, [shot('B1 · The tax', PNG_SHOWN)], { gallery: { mode: 'patch', remove: [], invalidate: ['A1'] } })] },
      turn,
      ...looked,
      turn,
      { do: 'advance', ms: 600_000 },
      ...looked,
    ],
  },
  {
    name: 'a review bot trusted from a task, once, and in no task that isn’t there',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { call: 'TrustBot', with: { taskId: 'task_missing', login: 'one[bot]' }, refused: true },
      { call: 'TrustBot', with: { ...task, login: ' CodeRabbitAI[bot] ' }, command: 'trusted' },
      { call: 'TrustBot', with: { ...task, login: ' CodeRabbitAI[bot] ' }, command: 'trusted' },
      { call: 'TrustBot', with: { ...task, login: 'coderabbitai[bot]' } },
      { call: 'TrustBot', with: { ...task, login: 'another[bot]' } },
      { call: 'GetProjectRules', with: { projectId: '$project.id' } },
    ],
  },
  {
    name: 'a task’s screenshots posted whose comment couldn’t be kept: posted again, it is the same comment, its pictures sent once',
    seed: 'fresh',
    folders,
    compared: ['answers', ...sent.filter((table) => !table.includes('mutation_receipts')), 'database › pull_request_pictures ', 'disk ›'],
    steps: [
      ...opened,
      { beside: [reported(1, [shot('A1 · The ledger', PNG_SHOWN), shot('The rounded <total>', GIF_SHOWN)])] },
      { beside: [{ refuses: 'UPDATE', of: 'pull_request_pictures', when: 'NEW.comment_id IS NOT NULL' }] },
      { ...posts([]), refused: true },
      ...looked,
      { beside: [{ takes: 'pull_request_pictures' }] },
      posts([]),
      ...looked,
    ],
  },
]
