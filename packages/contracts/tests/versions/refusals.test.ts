import { assert, describe, it } from '@effect/vitest'
import { Schema } from 'effect'

import { ApiError, codedError, ErrorCode, refusalOf, refusedAs, type SentCode } from '../../src/index'
import { PINNED_SENTENCES } from '../../src/testing'

/*
 * What a client decides an error by (src/versions/refusals.ts): its code, from a home of this release; from one of the
 * release before codes, which sends none, what it sent then: its reason, its why, and its words; and from a newer one,
 * whose code this client doesn't know, the same. A refusal a home before codes sent is decided as the code a home of
 * this release sends for it: never another, and never with another why.
 */

/** An error as a home of the release before codes sent it: its reason, its words, its why where it sent one, and no code. */
const before = (reason: string, message: string, why?: string) => new ApiError({ reason, message, ...(why === undefined ? {} : { why }) })

/**
 * Every refusal the release before codes made by hand (its runtime's `new ApiError(`, and the desktop's phones), in the
 * words it said, with a sample where they had facts; and the code a home of this release sends for it.
 */
const MADE: ReadonlyArray<readonly [reason: string, message: string, code: SentCode]> = [
  ['RequestFailed', 'Althar could not complete this action.', { _tag: 'RequestFailed' }],
  ['SnapshotRequired', 'Althar could not confirm this snapshot’s history position.', { _tag: 'SnapshotRequired', why: 'unconfirmed' }],
  ['SnapshotRequired', 'The change history moved while this snapshot was read. Read it again.', { _tag: 'SnapshotRequired', why: 'moved' }],
  [
    'SnapshotRequired',
    'This saved position belongs to another home or a newer database. Read a fresh snapshot before watching again.',
    { _tag: 'SnapshotRequired', why: 'elsewhere' },
  ],
  [
    'SnapshotRequired',
    'The saved position does not match this home’s current history. Read a fresh snapshot before watching again.',
    { _tag: 'SnapshotRequired', why: 'mismatch' },
  ],
  [
    'SnapshotRequired',
    'This saved position is older than the available change history. Read a fresh snapshot before watching again.',
    { _tag: 'SnapshotRequired', why: 'too_old' },
  ],
  [
    'CommandOutcomeUnknown',
    'Althar stopped before it could confirm this action. Check what happened before starting it again with a new command.',
    { _tag: 'CommandRefused', why: 'outcome_unknown' },
  ],
  [
    'CommandUnavailable',
    'Althar could not record this action. Its outcome is not confirmed.',
    { _tag: 'CommandRefused', why: 'unrecorded' },
  ],
  ['InvalidCommand', 'This action has an invalid command id.', { _tag: 'CommandRefused', why: 'bad_id' }],
  ['InvalidCommand', 'This action could not be encoded.', { _tag: 'CommandRefused', why: 'unencodable' }],
  ['CommandIdReused', 'This command id was already used for a different action or device.', { _tag: 'CommandRefused', why: 'id_reused' }],
  [
    'CommandCapacity',
    'Althar is handling too many actions from this device. Try again once they finish.',
    { _tag: 'CommandRefused', why: 'too_many' },
  ],
  [
    'AuthenticationFailed',
    'This connection could not authenticate. Check the home and pair the device again.',
    { _tag: 'DeviceRefused', why: 'connection_unauthenticated' },
  ],
  [
    'AuthenticationFailed',
    'This device could not authenticate. Pair it again with a new code from the home.',
    { _tag: 'DeviceRefused', why: 'unauthenticated' },
  ],
  ['SocketUnavailable', 'Althar could not open its private API connection.', { _tag: 'ConnectionRefused', why: 'no_socket' }],
  ['ConnectionRefused', 'The home refused this connection request.', { _tag: 'ConnectionRefused', why: 'refused' }],
  [
    'ClientAlreadyRegistered',
    'This key already belongs to a device. Use a new key to change its authority or pair it again.',
    { _tag: 'DeviceRefused', why: 'key_taken' },
  ],
  ['ClientLimit', 'Revoke an unused device before pairing another.', { _tag: 'DeviceRefused', why: 'too_many' }],
  ['ClientNotFound', 'This registered device was not found.', { _tag: 'DeviceRefused', why: 'not_found' }],
  ['ClientNotFound', 'Choose a connection device registered on this home.', { _tag: 'DeviceRefused', why: 'not_a_connection' }],
  [
    'ClientRevoked',
    'This device no longer has access. Pair it again with a new code from the home.',
    { _tag: 'DeviceRefused', why: 'revoked' },
  ],
  ['IdentityUnavailable', 'Althar could not read its device identities.', { _tag: 'DeviceRefused', why: 'unreadable' }],
  ['InvalidRequest', 'This device list request is invalid.', { _tag: 'DeviceRefused', why: 'bad_request' }],
  [
    'PairingRefused',
    'This pairing code is invalid, expired or already used. Create a new code on the host.',
    { _tag: 'PairingRefused', why: 'code' },
  ],
  [
    'PairingLimit',
    'Several pairing codes are active. Wait five minutes before creating another.',
    { _tag: 'PairingRefused', why: 'too_many' },
  ],
  [
    'PhonesCantReach',
    'Phones can’t reach this home yet. Let phones in, or configure its HTTPS access on the host, then make a code.',
    { _tag: 'PairingRefused', why: 'unreachable' },
  ],
  [
    'PhonesCantReach',
    'Althar couldn’t save whether phones are let in. Check the profile’s folder and try again.',
    { _tag: 'PhonesRefused', why: 'unsaved' },
  ],
  [
    'PhonesCantReach',
    'Althar couldn’t keep the certificate phones check. Check the profile’s folder and try again.',
    { _tag: 'PhonesRefused', why: 'certificate' },
  ],
  [
    'PhonesCantReach',
    'Phones are shut out now, but Althar couldn’t save that, so they’d be let in again when it restarts. Try again.',
    { _tag: 'PhonesRefused', why: 'shut_unsaved' },
  ],
  [
    'Forbidden',
    'This home’s HTTPS access is set on its host: run althar-host configure-network there.',
    { _tag: 'Forbidden', why: 'network' },
  ],
  ['ApprovalRefused', 'This approval could not be verified. Open it again from Althar.', { _tag: 'ApprovalRefused', why: 'unverified' }],
  [
    'ApprovalUnavailable',
    'This approval is unavailable. Open the request in Althar again.',
    { _tag: 'ApprovalRefused', why: 'unavailable' },
  ],
  ['ApprovalEnrollmentRefused', 'Althar could not register this security key.', { _tag: 'ApprovalRefused', why: 'key_refused' }],
  ['WorkersOff', 'This home takes no workers.', { _tag: 'WorkersOff', why: 'none' }],
  ['WorkersOff', 'This home takes workers only by its operator’s certificates.', { _tag: 'WorkersOff', why: 'certificates' }],
  ['WorkersOff', 'This home’s workers get their projects from its operator.', { _tag: 'WorkersOff', why: 'operator' }],
  ['WorkerNotRemoved', 'The worker didn’t answer.', { _tag: 'WorkerRefused', why: 'not_removed' }],
  ['WorkerNotUpdated', 'The worker didn’t answer.', { _tag: 'WorkerRefused', why: 'not_updated' }],
  ['WorkerNotAdded', 'That key is another worker’s.', { _tag: 'WorkerRefused', why: 'not_added' }],
  ['WorkerNotChanged', 'The home isn’t ready yet. Try again in a moment.', { _tag: 'WorkerRefused', why: 'not_changed' }],
  ['NotFound', 'This home has no such worker.', { _tag: 'NotFound', what: 'worker' }],
  ['NotFound', 'That project isn’t on this home.', { _tag: 'NotFound', what: 'project_here' }],
  ['NotFound', 'This worker file is unavailable.', { _tag: 'NotFound', what: 'worker_file' }],
  ['NotFound', 'The task has no file at src/a.ts.', { _tag: 'NotFound', what: 'task_file', name: 'src/a.ts' }],
  ['NotFound', 'No terminal term_1.', { _tag: 'NotFound', what: 'terminal', name: 'term_1' }],
  ['NotFound', 'This picture isn’t kept here.', { _tag: 'NotFound', what: 'picture' }],
  ['NotFound', 'This workspace snapshot is unavailable.', { _tag: 'NotFound', what: 'snapshot' }],
  ['NotFound', 'This worker preview connection is unavailable.', { _tag: 'NotFound', what: 'preview' }],
  [
    'WorkerUnavailable',
    'Finish downloading an earlier workspace snapshot first.',
    { _tag: 'WorkspaceSnapshotRefused', why: 'downloading' },
  ],
  [
    'WorkerUnavailable',
    'The worker is unavailable. You can still make a snapshot of the home’s copy.',
    { _tag: 'WorkspaceSnapshotRefused', why: 'unavailable' },
  ],
  [
    'WorkerUnavailable',
    'The worker did not return staged files for every repository.',
    { _tag: 'WorkspaceSnapshotRefused', why: 'unstaged' },
  ],
  [
    'WorkerUnavailable',
    'The task checkout changed while the snapshot was being made. Try again when work settles.',
    { _tag: 'WorkspaceSnapshotRefused', why: 'moved' },
  ],
  ['WorkerUnavailable', 'Althar could not make a verified workspace snapshot.', { _tag: 'WorkspaceSnapshotRefused', why: 'unverified' }],
  [
    'AcpConnectionRefused',
    'Close this agent’s active conversations before changing its connection.',
    { _tag: 'AgentConnectionRefused', why: 'active' },
  ],
  ['AcpConnectionRefused', 'The connection could not be saved. Try again.', { _tag: 'AgentConnectionRefused', why: 'unsaved' }],
  ['AcpConnectionRefused', 'This runtime does not support adding agents.', { _tag: 'AgentConnectionRefused', why: 'unsupported' }],
  ['AcpConnectionRefused', 'Check the connection’s name, executable and arguments.', { _tag: 'AgentConnectionRefused', why: 'invalid' }],
  [
    'AcpConnectionRefused',
    'Use the executable’s path without a shell command or surrounding spaces.',
    { _tag: 'AgentConnectionRefused', why: 'shell' },
  ],
  [
    'AcpConnectionRefused',
    'Choose modes that ask before commands and prevent a reader from editing.',
    { _tag: 'AgentConnectionRefused', why: 'modes' },
  ],
  [
    'AcpConnectionRefused',
    'Cancel the compatibility check before editing this connection.',
    { _tag: 'AgentConnectionRefused', why: 'checking' },
  ],
  ['AcpConnectionRefused', 'Save the connection before checking it.', { _tag: 'AgentConnectionRefused', why: 'not_saved' }],
  // The agents' catalog's words for one it blocks.
  ['AcpConnectionRefused', 'Factory Droid runs only in its own app.', { _tag: 'AgentConnectionRefused', why: 'blocked' }],
  ['Invalid', 'Say which task, or what parts, to keep.', { _tag: 'PresetRefused', why: 'nothing_kept' }],
  ['Invalid', 'Send attachments in a message alongside the goal.', { _tag: 'GoalRefused', why: 'attachments' }],
  ['Invalid', 'Goals belong to task conversations.', { _tag: 'GoalRefused', why: 'not_task' }],
  ['Invalid', 'Enter a goal between 1 and 4,000 characters.', { _tag: 'GoalRefused', why: 'length' }],
  ['Invalid', 'Start a goal on an open task.', { _tag: 'GoalRefused', why: 'closed' }],
  ['Invalid', 'An aside runs on the home.', { _tag: 'PlacementRefused', why: 'aside' }],
  ['Invalid', 'No worker is free for this task now.', { _tag: 'PlacementRefused', why: 'none_free' }],
  ['Invalid', 'This task has started already, so where it runs can’t change now.', { _tag: 'PlacementRefused', why: 'started' }],
  ['Invalid', 'Builder has no room for another task now.', { _tag: 'PlacementRefused', why: 'busy', name: 'Builder' }],
  [
    'Invalid',
    'Builder doesn’t offer gpt-6.2. Pick a model it has.',
    { _tag: 'PlacementRefused', why: 'model', name: 'Builder', model: 'gpt-6.2' },
  ],
  [
    'Invalid',
    'The worker went away. Reconnect it and move it again, or move it from what its last turn brought home.',
    { _tag: 'PlacementRefused', why: 'close_failed', name: 'Builder' },
  ],
  [
    'OpenElsewhere',
    'Codex still has this conversation open in another window. Close it there and send again.',
    { _tag: 'OpenElsewhere', agent: 'codex' },
  ],
]

/** The whys a refusal the runtime said in words sent before codes, by the code's: none where it sent none. */
const sentWhy = (code: SentCode): string | undefined => {
  switch (code._tag) {
    case 'FolderRefused':
    case 'CloneRefused':
    case 'PublishRefused':
    case 'ConnectorFailed':
    case 'CantMerge':
      return code.why
    case 'PushRefused':
      return code.why.replace(/^sign_in_/, '')
    case 'UndoRefused':
      return code.why === 'edited' || code.why === 'edited_between' ? 'edited' : code.why === 'staged' ? 'staged' : undefined
    default:
      return undefined
  }
}

/** The reason the release before codes sent a code's refusal by, where the code is named otherwise. */
const reasonOf = (code: SentCode): string =>
  code._tag === 'PresetRefused' ? (code.why === 'name_taken' ? 'ChangeRefused' : 'Invalid') : code._tag

/**
 * The refusals whose words have facts in them for some of their whys, which a client before codes read only in words,
 * and this one decides by name alone there: the rest are told by their why, as a home of this release tells it.
 */
const WORDED = new Set([
  'NoChangeToOpen',
  'NotARepository',
  'FolderRefused',
  'RepositoryRefused',
  'ImageRefused',
  'FileRefused',
  'NoteRefused',
  'TableRefused',
  'InstructionsRefused',
  'ChangeRefused',
  'ServerRefused',
  'UndoRefused',
  'BranchRefused',
  'ScreenshotsRefused',
  'AttachRefused',
  'ReviewRefused',
  'LaunchRefused',
  'PlacementRefused',
  'SkillRefused',
  // New with codes: no client before them was ever sent it, and its words name the worker.
  'NotHome',
  // New: no client before it was ever sent it, and its words name the worker and the task.
  'WorkerRemoveRefused',
])

describe('a refusal', () => {
  it('is its code’s name and why, whatever reason it was sent by', () => {
    const taken = codedError({ _tag: 'PublishRefused', why: 'taken', remote: 'a/b', host: 'GitHub' })
    assert.deepStrictEqual(refusalOf(taken), { name: 'PublishRefused', why: 'taken' })
    assert.isTrue(refusedAs(taken, 'PublishRefused', 'taken'))
    assert.isFalse(refusedAs(taken, 'PublishRefused', 'has_remote'))
    assert.isTrue(
      refusedAs(
        codedError({ _tag: 'WorkspaceSnapshotRefused', why: 'unavailable' }, { reason: 'WorkerUnavailable' }),
        'WorkspaceSnapshotRefused',
      ),
    )
    assert.deepStrictEqual(refusalOf(codedError({ _tag: 'NotFound', what: 'picture' })), { name: 'NotFound', why: 'picture' })
  })

  it('made by hand before codes is decided as the code a home of this release sends for it', () => {
    for (const [reason, message, code] of MADE)
      assert.deepStrictEqual(refusalOf(before(reason, message)), refusalOf(codedError(code, { reason })), `${reason}: ${message}`)
    // A command whose outcome a home before codes couldn't confirm is unknown, never refused: the person mustn't send it again.
    assert.isTrue(refusedAs(before('CommandOutcomeUnknown', 'Althar stopped.'), 'CommandRefused', 'outcome_unknown'))
    assert.isTrue(refusedAs(before('CommandUnavailable', 'Althar could not record it.'), 'CommandRefused', 'unrecorded'))
    // Not found in words of no code's, as a canvas removed or a file a worker couldn't give in its own words, is not found:
    // a draft on a removed canvas is on an earlier version (canvases/draftVersions.ts).
    assert.isTrue(refusedAs(before('NotFound', 'Canvas was removed'), 'NotFound'))
    assert.isTrue(refusedAs(before('NotFound', 'The worker couldn’t read src/a.ts.'), 'NotFound'))
  })

  it('said in words before codes is decided as its code, never with another why', () => {
    let told = 0
    for (const { code, said } of PINNED_SENTENCES) {
      if (said === undefined) continue
      const name = JSON.stringify(code)
      const was = refusalOf(before(reasonOf(code), said, sentWhy(code)))
      const now = refusalOf(codedError(code))
      assert.strictEqual(was?.name, now?.name, name)
      if (was?.why !== undefined) assert.strictEqual(was.why, now?.why, name)
      // Told by its why, wherever its words are its own sentence for it, or it sent its why.
      if (!WORDED.has(code._tag)) assert.strictEqual(was?.why, now?.why, name)
      if (was?.why !== undefined) told += 1
    }
    assert.isAbove(told, 300)
  })

  it('is told by what its words said before codes: a document too large, an undo of files edited, a push a connection made', () => {
    assert.isTrue(
      refusedAs(
        before('DocumentRefused', 'This document is too large to show here. Open it in your editor.'),
        'DocumentRefused',
        'too_large',
      ),
    )
    assert.isFalse(refusedAs(before('DocumentRefused', 'This file isn’t in the task’s worktree.'), 'DocumentRefused', 'too_large'))
    assert.isTrue(
      refusedAs(
        before('UndoRefused', 'This file was edited between the turns being undone. Keep or move those edits first. a.ts', 'edited'),
        'UndoRefused',
        'edited_between',
      ),
    )
    assert.deepStrictEqual(
      refusalOf(
        before(
          'PushRefused',
          'GitHub didn’t take ann’s token for a push to o/r. Connect GitHub again in Settings › Code hosts, then try again.',
          'denied',
        ),
      ),
      { name: 'PushRefused', why: 'sign_in_denied' },
    )
    // Its words name the client's own end of a connection, which is no code of a home's.
    assert.deepStrictEqual(refusalOf(before('AuthenticationFailed', 'This connection changed its expected home or authority.')), {
      name: 'AuthenticationFailed',
    })
  })

  it('is read from a newer home whose code this client doesn’t know by the reason it sent', () => {
    const code = Schema.decodeUnknownSync(ErrorCode)({ _tag: 'PollClosed', poll: 'p' })
    const error = new ApiError({ reason: 'SessionRunning', message: 'An agent is already working on this task.', code })
    assert.deepStrictEqual(refusalOf(error), { name: 'SessionRunning' })
  })

  it('is nothing for what isn’t the API’s error', () => {
    assert.isUndefined(refusalOf(new Error('boom')))
    assert.isUndefined(refusalOf({ reason: 'NotFound' }))
    assert.isFalse(refusedAs(undefined, 'NotFound'))
  })
})
