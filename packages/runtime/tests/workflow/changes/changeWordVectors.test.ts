import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { codeOf, saidOf } from '../../../src/kit/errors/errorCodes'
import {
  AttachRefused,
  CantMerge,
  ChangedSinceSeen,
  NoChangeToOpen,
  NotInWorkspace,
  PushRefused,
  ShipRefused,
} from '../../../src/kit/errors/errors'
import { words } from '../../../src/store/words/words'

/*
 * What the window is told where a task's change can't be shipped, merged, opened or pushed, kept for the Rust to say the
 * same (apps/runtime/crates/api/src/change_words.rs): each kind, and each reason of it.
 */

const taskId = 'task_1'
const PUSHES = [
  'behind',
  'denied',
  'forbidden',
  'protected',
  'unreachable',
  'unanswered',
  'refused',
  'failed',
  'moved',
  'never',
  'contributor_force_push',
  'maintainer_edits_disabled',
  'fork_gone',
  'unplaced',
  'no_push_address',
  'queued',
] as const
const FACTS = [
  {},
  { host: 'GitHub', said: 'pre-receive hook declined', detail: 'remote: pre-receive hook declined\nexit 1' },
  {
    host: 'GitHub',
    said: 'https://you:made-up-for-a-test@github.com/a.git is closed',
    detail: 'https://you:made-up-for-a-test@github.com',
  },
] as const
const SIGN_INS = [
  { account: 'you', kind: 'token', product: 'github', repository: 'meridian/api' },
  { account: 'you', kind: 'app', product: 'github', repository: 'meridian/api', cause: 'token' },
  { account: 'you', kind: 'token', product: 'gitlab', repository: 'meridian/tools/api', cause: 'role' },
  { account: 'you', kind: 'token', product: 'gitlab', repository: 'api', cause: 'token' },
] as const
const SAID = ['', 'Permission to meridian/api.git denied to you.', 'Resource not accessible', 'It ended!']

const refusals = [
  ...PUSHES.flatMap((why) => FACTS.map((facts) => new PushRefused({ taskId, why, remote: 'PR #1', ...facts }))),
  ...(['denied', 'forbidden'] as const).flatMap((why) =>
    SIGN_INS.flatMap((signIn) =>
      SAID.map(
        (said, at) =>
          new PushRefused({ taskId, why, remote: 'meridian/api/retry', said, signIn, ...(at % 2 === 0 ? { host: 'Code' } : {}) }),
      ),
    ),
  ),
  ...(['held', 'working', 'nothing', 'not_shipping', 'merging'] as const).map((why) => new ShipRefused({ taskId, why })),
  ...(
    [
      'pull_request',
      'settled',
      'changed',
      'conflicts',
      'resolving',
      'busy',
      'submodule',
      'unreadable',
      'untracked',
      'moved',
      'nothing',
    ] as const
  ).flatMap((why) => [
    new CantMerge({ taskId, why, detail: '' }),
    new CantMerge({ taskId, why, detail: 'a.ts and b.ts', into: 'web’s main', files: ['a.ts', 'b.ts'] }),
  ]),
  ...(['working', 'settled', 'opened', 'nothing', 'uncommitted', 'conflicts'] as const).flatMap((why) => [
    new NoChangeToOpen({ taskId, why }),
    new NoChangeToOpen({ taskId, why, detail: 'a.ts and 6 more', files: ['a', 'b', 'c', 'd', 'e', 'f', 'g'] }),
  ]),
  new NoChangeToOpen({ taskId, why: 'elsewhere', branch: 'althar/retry', on: 'fix-login' }),
  new NoChangeToOpen({ taskId, why: 'elsewhere', branch: 'althar/retry' }),
  ...(['kept', 'old', 'sign_in', 'push'] as const).flatMap((why) => [
    new NotInWorkspace({ taskId, why, name: 'hermes-box' }),
    new NotInWorkspace({ taskId, why, name: 'hermes-box', said: ' fatal: bad object HEAD ' }),
    new NotInWorkspace({ taskId, why, name: 'hermes-box', said: 'It ended!' }),
  ]),
  new ChangedSinceSeen({ taskId }),
  new ChangedSinceSeen({ taskId, what: 'branch' }),
  new ChangedSinceSeen({ taskId, what: 'folder' }),
]
/** Why a pull request can't be attached to a task, each with every fact one of them says. */
const facts = {
  name: 'PR #185',
  state: 'closed',
  branch: 'sam/retry',
  path: 'northwind/api',
  pushes: 'northwind/web',
  task: 'fix-login',
  files: ['a', 'b', 'c', 'd', 'e', 'f', 'g'],
  repositories: ['api', 'web'],
  said: 'No.',
}
const attaching = (
  [
    'task_closed',
    'link_unconnected',
    'not_a_pull_request',
    'other_repository',
    'no_number',
    'repository_unconnected',
    'several',
    'not_there',
    'host_said',
    'closed',
    'unplaced',
    'fork_gone',
    'edits_disabled',
    'cant_push',
    'elsewhere',
    'followed',
    'sent_to',
    'unfetched',
    'branch_taken',
    'lead_working',
    'uncommitted',
    'conflicts',
  ] as const
).flatMap((why) => [
  { _tag: 'AttachRefused', why } as const,
  { _tag: 'AttachRefused', why, ...facts } as const,
  { _tag: 'AttachRefused', why, ...facts, files: ['a.ts'] } as const,
])

describe('a change’s refusal, as the window is told it, held for the Rust', () => {
  const kept = vectors(new URL('../../../../../apps/runtime/crates/api/tests/vectors/changeWords.json', import.meta.url))
  afterAll(() => kept.kept())

  it('says each refusal', () => {
    for (const [at, refusal] of refusals.entries())
      kept.vector(
        `refusal ${at + 1}`,
        { _tag: refusal._tag, ...Object.fromEntries(Object.entries(refusal)) },
        {
          ...words(refusal, (id) => id),
          code: codeOf(refusal),
        },
      )
    for (const [at, code] of attaching.entries()) {
      const refusal = new AttachRefused({ taskId, code, message: saidOf(code) })
      kept.vector(`attaching ${at + 1}`, code, { ...words(refusal, (id) => id), code: codeOf(refusal) })
    }
  })
})
