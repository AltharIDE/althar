/* What a workspace refuses: pairing, phones, the relay, goals (contracts’ words/workspaceWords.ts). */

import { formats } from '../../formats'

const { number } = formats('en-GB')

export const workspace = {
  /** A saved place in the workspace's history a client can't go on from, by why. */
  snapshotRequired: {
    unconfirmed: 'Althar could not confirm this snapshot’s history position.',
    moved: 'The change history moved while this snapshot was read. Read it again.',
    elsewhere: 'This saved position belongs to another workspace or a newer database. Read a fresh snapshot before watching again.',
    mismatch: 'The saved position does not match this workspace’s current history. Read a fresh snapshot before watching again.',
    too_old: 'This saved position is older than the available change history. Read a fresh snapshot before watching again.',
    unknown: undefined,
  },

  /** An action's receipt that refuses it, by why. */
  commandRefused: {
    outcome_unknown: 'Althar stopped before it could confirm this action. Check what happened before starting it again with a new command.',
    unrecorded: 'Althar could not record this action. Its outcome is not confirmed.',
    bad_id: 'This action has an invalid command id.',
    unencodable: 'This action could not be encoded.',
    id_reused: 'This command id was already used for a different action or device.',
    too_many: 'Althar is handling too many actions from this device. Try again once they finish.',
    unknown: undefined,
  },

  /** A device or connection the workspace turns away, by why. */
  deviceRefused: {
    unauthenticated: 'This device could not authenticate. Pair it again with a new code from the workspace.',
    connection_unauthenticated: 'This connection could not authenticate. Check the workspace and pair the device again.',
    revoked: 'This device no longer has access. Pair it again with a new code from the workspace.',
    key_taken: 'This key already belongs to a device. Use a new key to change its authority or pair it again.',
    too_many: 'Revoke an unused device before pairing another.',
    not_found: 'This registered device was not found.',
    not_a_connection: 'Choose a connection device registered on this workspace.',
    unreadable: 'Althar could not read its device identities.',
    bad_request: 'This device list request is invalid.',
    unknown: undefined,
  },

  connectionRefused: {
    refused: 'The workspace refused this connection request.',
    no_socket: 'Althar could not open its private API connection.',
    unknown: undefined,
  },

  pairingRefused: {
    code: 'This pairing code is invalid, expired or already used. Create a new code on the host.',
    too_many: 'Several pairing codes are active. Wait five minutes before creating another.',
    unreachable: 'Phones can’t reach this workspace yet. Let phones in, or configure its HTTPS access on the host, then make a code.',
    unknown: undefined,
  },

  /** Phones not let in or shut out as asked, by why: a port taken, naming the workspace's computer, its home says. */
  phonesRefused: {
    unsaved: 'Althar couldn’t save whether phones are let in. Check the profile’s folder and try again.',
    certificate: 'Althar couldn’t keep the certificate phones check. Check the profile’s folder and try again.',
    port_taken: undefined,
    shut_unsaved: 'Phones are shut out now, but Althar couldn’t save that, so they’d be let in again when it restarts. Try again.',
    unknown: undefined,
  },

  /** Reach this computer from anywhere not changed as asked, by why. */
  relayRefused: {
    unsaved: 'Althar couldn’t save whether this computer is reached from anywhere. Check the profile’s folder and try again.',
    key: 'Althar couldn’t keep this computer’s relay key. Check the profile’s folder and try again.',
    unknown: undefined,
  },

  approvalRefused: {
    unverified: 'This approval could not be verified. Open it again from Althar.',
    unavailable: 'This approval is unavailable. Open the request in Althar again.',
    key_refused: 'Althar could not register this security key.',
    mismatch: 'This approval was for something else. Approve it again.',
    not_needed: 'This phone can do that without approving it.',
    unknown: undefined,
  },

  /** A phone's approvals (ADR-119): what the workspace says of one it can't take. */
  approvalRequired: 'This needs your approval on the phone. Approve it again.',
  approvalExpired: 'This approval expired. Approve it again.',
  approvalStale: 'This changed since you approved it. Check it and approve it again.',
  approvalNotEnrolled: 'This phone can’t approve on this workspace. Turn approvals on for it again from your computer.',

  /** A phone's approval key not enrolled, or an approver not changed, by why. */
  approverRefused: {
    enrollment: 'This code to turn on approvals expired or was used. Make a new one from your computer.',
    other_device: 'This code to turn on approvals is for another device.',
    device: 'This device isn’t paired with the workspace any more. Pair it again.',
    proof: 'Althar couldn’t check this phone’s approval key. Try turning approvals on again.',
    key_taken: 'This approval key already belongs to another approver.',
    attestation: 'This phone couldn’t prove its approval key is kept safely enough to approve with.',
    attestation_unavailable: 'This workspace can’t check phones’ approval keys yet. Update Althar on it.',
    not_found: 'This approver isn’t there any more.',
    revoked: 'This approver was turned off.',
    unknown: undefined,
  },

  workersOff: {
    none: 'This workspace takes no workers.',
    certificates: 'This workspace takes workers only by its operator’s certificates.',
    operator: 'This workspace’s workers get their projects from its operator.',
    unknown: undefined,
  },

  /** A worker not removed, by why: what keeps it, and where a task couldn't come back, which and what its move said. */
  workerRemoveRefused: {
    /** `count` is how many tasks its leads are at work on there, where the workspace knows. */
    working: (name: string, count: number | undefined) =>
      count === undefined || count === 0
        ? `${name} is at work. Stop its work to remove it.`
        : `${name} is at work on ${count === 1 ? 'a task' : `${number(count)} tasks`}. Stop its work to remove it.`,
    stranded: (name: string) => `${name} went offline during a task. Start it again so it can stop that work, then remove it.`,
    /** `task` is the title of the task that couldn't come back, and `problem` what its move said, where known. */
    kept: (name: string, task: string | undefined, problem: string | undefined) =>
      `${task === undefined ? 'A task' : `“${task}”`} couldn’t come back from ${name}, so ${name} stays${
        problem === undefined ? '. Try again in a moment.' : `: ${problem}`
      }`,
    /** A task moved to it before Remove was pressed, still on its way: it goes once that move is done. */
    arriving: (name: string) => `A task is still moving to ${name}. Remove it once that move is done.`,
    /** Gone offline as it was removed, the person not told its tasks would move as its last turn there left them. */
    offline: (name: string) =>
      `${name} went offline as it was being removed, so its tasks didn’t move from it. Remove it again to move them as its last turn there left them.`,
  },

  /** A folder snapshot not made, by why: the workspace's copy behind, or the worker's own refusal, as the workspace says it. */
  folderSnapshotRefused: {
    downloading: 'Finish downloading an earlier folder snapshot first.',
    unavailable: 'The worker is unavailable. You can still make a snapshot of the workspace’s copy.',
    unstaged: 'The worker did not return staged files for every repository.',
    moved: 'The task checkout changed while the snapshot was being made. Try again when work settles.',
    unverified: 'Althar could not make a verified folder snapshot.',
    behind: undefined,
    worker_said: undefined,
    unknown: undefined,
  },

  /** A person's own agent connection not changed, by why: one blocked, by the words of the agents' catalog, as the workspace says it. */
  agentConnectionRefused: {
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
  },

  goalRefused: {
    not_task: 'Goals belong to task conversations.',
    /** `most` is the longest a goal may be, in characters. */
    length: (most: number) => `Enter a goal between 1 and ${number(most)} characters.`,
    closed: 'Start a goal on an open task.',
    attachments: 'Send attachments in a message alongside the goal.',
    unknown: undefined,
  },

  /** What Althar Cloud refused of the person's account, or couldn't be asked, by why. */
  cloudRefused: {
    unreachable: 'Althar couldn’t reach Althar Cloud. Check your connection, and try again.',
    signed_out: 'This computer isn’t signed in to Althar any more. Sign in again, and try again.',
    name_malformed: 'A name is 1 to 200 characters, on one line.',
    handle_malformed: 'A handle is lowercase letters, numbers and single hyphens between them, up to 39 characters.',
    handle_taken: (handle: string | undefined) => (handle === undefined ? 'That handle is taken.' : `@${handle} is taken.`),
    picture_unreadable: 'That isn’t a picture Althar can use. Choose a PNG, JPEG or WebP.',
    picture_too_large: 'That picture is too large. Choose one under 5 MB, at most 8192 pixels on a side.',
    confirm: 'Confirm it’s you with your passkey first.',
    sign_in_again: 'Sign in again first: this needs a sign-in from the last 10 minutes.',
    sole_owner: 'You’re the only owner of an organization. Hand it on, or delete it, first.',
    gone: 'That isn’t on your account any more.',
    another_account: 'This computer is signed in to another Althar account now, so nothing was changed.',
    refused: 'Althar Cloud didn’t take that. Try again.',
    unknown: undefined,
  },
}
