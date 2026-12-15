import { GOAL_LENGTH } from '../messages/goals'
import type { CodeOf } from '../versions/errorCodes'

/*
 * What a client says of the codes about its home itself: a place in its history, an action's receipt, devices,
 * pairing and approvals, its workers and their snapshots, a person's own agent connection, and a goal. Each in the
 * words the runtime said before codes. What another part of the home said, as what manages its workers, the home says.
 */

/** A saved place in the home's history a client can't go on from, by why. */
export const snapshotRequired = {
  unconfirmed: 'Althar could not confirm this snapshot’s history position.',
  moved: 'The change history moved while this snapshot was read. Read it again.',
  elsewhere: 'This saved position belongs to another home or a newer database. Read a fresh snapshot before watching again.',
  mismatch: 'The saved position does not match this home’s current history. Read a fresh snapshot before watching again.',
  too_old: 'This saved position is older than the available change history. Read a fresh snapshot before watching again.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'SnapshotRequired'>['why'], string | undefined>

/** An action's receipt that refuses it, by why. */
export const commandRefused = {
  outcome_unknown: 'Althar stopped before it could confirm this action. Check what happened before starting it again with a new command.',
  unrecorded: 'Althar could not record this action. Its outcome is not confirmed.',
  bad_id: 'This action has an invalid command id.',
  unencodable: 'This action could not be encoded.',
  id_reused: 'This command id was already used for a different action or device.',
  too_many: 'Althar is handling too many actions from this device. Try again once they finish.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'CommandRefused'>['why'], string | undefined>

/** A device or connection the home turns away, by why. */
export const deviceRefused = {
  unauthenticated: 'This device could not authenticate. Pair it again with a new code from the home.',
  connection_unauthenticated: 'This connection could not authenticate. Check the home and pair the device again.',
  revoked: 'This device no longer has access. Pair it again with a new code from the home.',
  key_taken: 'This key already belongs to a device. Use a new key to change its authority or pair it again.',
  too_many: 'Revoke an unused device before pairing another.',
  not_found: 'This registered device was not found.',
  not_a_connection: 'Choose a connection device registered on this home.',
  unreadable: 'Althar could not read its device identities.',
  bad_request: 'This device list request is invalid.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'DeviceRefused'>['why'], string | undefined>

export const connectionRefused = {
  refused: 'The home refused this connection request.',
  no_socket: 'Althar could not open its private API connection.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'ConnectionRefused'>['why'], string | undefined>

export const pairingRefused = {
  code: 'This pairing code is invalid, expired or already used. Create a new code on the host.',
  too_many: 'Several pairing codes are active. Wait five minutes before creating another.',
  unreachable: 'Phones can’t reach this home yet. Let phones in, or configure its HTTPS access on the host, then make a code.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'PairingRefused'>['why'], string | undefined>

/** Phones not let in or shut out as asked, by why: a port taken, naming the home's computer, its home says. */
export const phonesRefused = {
  unsaved: 'Althar couldn’t save whether phones are let in. Check the profile’s folder and try again.',
  certificate: 'Althar couldn’t keep the certificate phones check. Check the profile’s folder and try again.',
  port_taken: undefined,
  shut_unsaved: 'Phones are shut out now, but Althar couldn’t save that, so they’d be let in again when it restarts. Try again.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'PhonesRefused'>['why'], string | undefined>

/** Reach this computer from anywhere not changed as asked, by why. */
export const relayRefused = {
  unsaved: 'Althar couldn’t save whether this computer is reached from anywhere. Check the profile’s folder and try again.',
  key: 'Althar couldn’t keep this computer’s relay key. Check the profile’s folder and try again.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'RelayRefused'>['why'], string | undefined>

export const approvalRefused = {
  unverified: 'This approval could not be verified. Open it again from Althar.',
  unavailable: 'This approval is unavailable. Open the request in Althar again.',
  key_refused: 'Althar could not register this security key.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'ApprovalRefused'>['why'], string | undefined>

export const workersOff = {
  none: 'This home takes no workers.',
  certificates: 'This home takes workers only by its operator’s certificates.',
  operator: 'This home’s workers get their projects from its operator.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'WorkersOff'>['why'], string | undefined>

/** A worker not removed, by why: what keeps it, and where a task couldn't come home, which and what its move said. */
export const workerRemoveRefused = (code: CodeOf<'WorkerRemoveRefused'>): string | undefined => {
  const { name } = code
  switch (code.why) {
    case 'working':
      return code.count === undefined || code.count === 0
        ? `${name} is at work. Stop its work to remove it.`
        : `${name} is at work on ${code.count === 1 ? 'a task' : `${code.count} tasks`}. Stop its work to remove it.`
    case 'stranded':
      return `${name} went offline during a task. Start it again so it can stop that work, then remove it.`
    case 'kept':
      return `${code.task === undefined ? 'A task' : `“${code.task}”`} couldn’t come home from ${name}, so ${name} stays${
        code.problem === undefined ? '. Try again in a moment.' : `: ${code.problem}`
      }`
    // A task on its way to it, moved there before Remove was pressed: it goes once that move is done.
    case 'arriving':
      return `A task is still moving to ${name}. Remove it once that move is done.`
    case 'unknown':
      return undefined
  }
}

/** A workspace snapshot not made, by why: the home's copy behind, or the worker's own refusal, as the home says it. */
export const workspaceSnapshotRefused = {
  downloading: 'Finish downloading an earlier workspace snapshot first.',
  unavailable: 'The worker is unavailable. You can still make a snapshot of the home’s copy.',
  unstaged: 'The worker did not return staged files for every repository.',
  moved: 'The task checkout changed while the snapshot was being made. Try again when work settles.',
  unverified: 'Althar could not make a verified workspace snapshot.',
  behind: undefined,
  worker_said: undefined,
  unknown: undefined,
} as const satisfies Record<CodeOf<'WorkspaceSnapshotRefused'>['why'], string | undefined>

/** A person's own agent connection not changed, by why: one blocked, by the words of the agents' catalog, as the home says it. */
export const agentConnectionRefused = {
  active: 'Close this agent’s active conversations before changing its connection.',
  unsaved: 'The connection could not be saved. Try again.',
  unsupported: 'This runtime does not support adding agents.',
  invalid: 'Check the connection’s name, executable and arguments.',
  shell: 'Use the executable’s path without a shell command or surrounding spaces.',
  modes: 'Choose modes that ask before commands and prevent a reader from editing.',
  checking: 'Cancel the compatibility check before editing this connection.',
  not_saved: 'Save the connection before checking it.',
  blocked: undefined,
  unknown: undefined,
} as const satisfies Record<CodeOf<'AgentConnectionRefused'>['why'], string | undefined>

export const goalRefused = {
  not_task: 'Goals belong to task conversations.',
  length: `Enter a goal between 1 and ${GOAL_LENGTH.toLocaleString('en')} characters.`,
  closed: 'Start a goal on an open task.',
  attachments: 'Send attachments in a message alongside the goal.',
  unknown: undefined,
} as const satisfies Record<CodeOf<'GoalRefused'>['why'], string | undefined>

/** What Althar Cloud refused of the person's account, or couldn't be asked, by why. */
export const cloudRefused = ({ why, handle }: CodeOf<'CloudRefused'>): string | undefined => {
  switch (why) {
    case 'unreachable':
      return 'Althar couldn’t reach Althar Cloud. Check your connection, and try again.'
    case 'signed_out':
      return 'This computer isn’t signed in to Althar any more. Sign in again, and try again.'
    case 'name_malformed':
      return 'A name is 1 to 200 characters, on one line.'
    case 'handle_malformed':
      return 'A handle is lowercase letters, numbers and single hyphens between them, up to 39 characters.'
    case 'handle_taken':
      return handle === undefined ? 'That handle is taken.' : `@${handle} is taken.`
    case 'picture_unreadable':
      return 'That isn’t a picture Althar can use. Choose a PNG, JPEG or WebP.'
    case 'picture_too_large':
      return 'That picture is too large. Choose one under 5 MB, at most 8192 pixels on a side.'
    case 'confirm':
      return 'Confirm it’s you with your passkey first.'
    case 'sign_in_again':
      return 'Sign in again first: this needs a sign-in from the last 10 minutes.'
    case 'sole_owner':
      return 'You’re the only owner of an organization. Hand it on, or delete it, first.'
    case 'gone':
      return 'That isn’t on your account any more.'
    case 'another_account':
      return 'This computer is signed in to another Althar account now, so nothing was changed.'
    case 'refused':
      return 'Althar Cloud didn’t take that. Try again.'
    default:
      return undefined
  }
}
