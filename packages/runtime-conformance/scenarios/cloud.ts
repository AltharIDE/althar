import type { Scenario } from '../src/scenario/scenario'
import { goesBy, opened, said } from './turns'

/*
 * The person's Althar account, in Althar Cloud, faked (src/process/cloud.ts): signing in by a code the browser confirms, what
 * they change of it, and each way a sign-in ends; with every call the cloud was made, and who signed it.
 */

type Steps = Scenario['steps']

const START = { call: 'StartCloudSignIn', keep: 'signing' } as const
const STANDS = { call: 'GetCloudSignIn', with: { flowId: '$signing.flowId' } } as const
const ACCOUNT = { call: 'GetCloudAccount' } as const
const HEARD = { cloud: 'heard' } as const
/** The same once the cloud has heard the last a sign-in sets going: this computer's key, and the pass for it. */
const HEARD_SIGNED_IN = { ...HEARD, until: 'relay-pass' } as const

/** Signed in, the code confirmed before it is asked for the first time. */
const signedIn = (confirms: 'mara' | 'lena' = 'mara'): Steps => [{ cloud: { confirms } }, START, STANDS]

const minutes = (count: number) => ({ do: 'advance', ms: count * 60_000 }) as const

export const cloud: ReadonlyArray<Scenario> = [
  {
    name: 'signing in to Althar by a code the browser confirms, and out',
    seed: 'opened',
    steps: [
      { call: 'StartCloudSignIn' },
      ACCOUNT,
      { accounts: true },
      ACCOUNT,
      { call: 'GetCloudSignIn', with: { flowId: 'cloud_missing' } },
      ...signedIn(),
      ACCOUNT,
      HEARD,
      // Signed in again, the session before is ended with the new one's token.
      ...signedIn(),
      ACCOUNT,
      HEARD,
      { call: 'SignOutOfCloud' },
      ACCOUNT,
      HEARD,
      ...signedIn('lena'),
      ACCOUNT,
      // Off, nobody reads as signed in and nothing is forgotten; on, who they are is read again.
      { accounts: false },
      ACCOUNT,
      { call: 'SignOutOfCloud' },
      { call: 'GetCloudPlaces', refused: true },
      { accounts: true },
      ACCOUNT,
      HEARD,
    ],
  },
  {
    name: 'a sign-in to Althar the cloud refuses, each way it does',
    seed: 'opened',
    steps: [
      { accounts: true },
      ...['access_denied', 'expired_token', 'device_taken', 'device_revoked', 'something_new'].flatMap((polls): Steps => [
        { cloud: { polls } },
        START,
        STANDS,
      ]),
      { cloud: { polls: null } },
      ...signedIn(),
      HEARD,
    ],
  },
  {
    name: 'a sign-in to Althar left as it waits, and one a second stops',
    seed: 'opened',
    steps: [
      { accounts: true },
      { ...START, during: true },
      { ...START, during: true, keep: 'second' },
      { ...STANDS, during: true },
      { call: 'CancelCloudSignIn', with: { flowId: '$second.flowId' } },
      { call: 'GetCloudSignIn', with: { flowId: '$second.flowId' } },
      { call: 'CancelCloudSignIn', with: { flowId: '$second.flowId' } },
      ACCOUNT,
    ],
  },
  {
    name: 'the person’s Althar account, changed: their name, handle and picture, what is refused, and their ways in',
    seed: 'opened',
    steps: [
      { call: 'ChangeCloudProfile', with: { name: 'Mara' }, refused: true },
      { accounts: true },
      { call: 'ChangeCloudProfile', with: { name: 'Mara' }, refused: true },
      ...signedIn(),
      { call: 'ChangeCloudProfile', with: { name: ' Mara O. ', handle: 'Mara-O' }, command: 'renamed' },
      { call: 'ChangeCloudProfile', with: { name: ' Mara O. ', handle: 'Mara-O' }, command: 'renamed' },
      { call: 'ChangeCloudProfile', with: { handle: ' Admin ' }, refused: true },
      { call: 'ChangeCloudProfile', with: { handle: 'mara o' }, refused: true },
      { call: 'ChangeCloudProfile', with: { name: '  ' }, refused: true },
      { call: 'SetCloudPicture', with: { mediaType: 'image/png', bodyBase64: 'iVBORw0KGgo=' } },
      ACCOUNT,
      { call: 'SetCloudPicture', with: { mediaType: 'image/png', bodyBase64: 'iVA=' }, refused: true },
      { call: 'RemoveCloudPicture' },
      ACCOUNT,
      { call: 'GetCloudSignInWays' },
      { call: 'GetCloudPlaces' },
      { call: 'RemoveCloudPasskey', with: { passkeyId: 'cred/2' }, refused: true },
      { call: 'ConfirmCloudIdentity' },
      { cloud: { confirmed: true } },
      { call: 'RemoveCloudPasskey', with: { passkeyId: 'cred/2', account: 'act_1' } },
      { call: 'UnlinkCloudProvider', with: { provider: 'github' } },
      { call: 'UnlinkCloudProvider', with: { provider: 'github', account: 'act_2' }, refused: true },
      { cloud: { fails: { status: 413 } } },
      { call: 'SetCloudPicture', with: { mediaType: 'image/png', bodyBase64: 'iVBORw0KGgo=' }, refused: true },
      { cloud: { fails: { status: 503, reason: 'service_unavailable' } } },
      { call: 'GetCloudPlaces', refused: true },
      { cloud: { fails: null } },
      HEARD,
      // This computer's alone: no device's, and no agent's.
      { ...ACCOUNT, as: 'device', refused: true },
      { call: 'SignOutOfCloud', as: 'actor', refused: true },
    ],
  },
  {
    name: 'the person’s Althar account deleted in thirty days, and kept after all',
    seed: 'opened',
    steps: [
      { accounts: true },
      ...signedIn(),
      { call: 'ScheduleCloudDeletion', with: { account: 'act_1' }, refused: true },
      { cloud: { confirmed: true } },
      { call: 'ScheduleCloudDeletion', with: { account: 'act_2' }, refused: true },
      { call: 'ScheduleCloudDeletion', with: { account: 'act_1' }, command: 'deletes' },
      { call: 'ScheduleCloudDeletion', with: { account: 'act_1' }, command: 'deletes' },
      ACCOUNT,
      { call: 'ChangeCloudProfile', with: { name: 'Mara' } },
      { call: 'CancelCloudDeletion' },
      ACCOUNT,
      { call: 'CancelCloudDeletion' },
      HEARD,
    ],
  },
  {
    name: 'an Althar session renewed as it ends, read again each quarter of an hour, and ended elsewhere',
    seed: 'opened',
    steps: [
      { accounts: true },
      ...signedIn(),
      HEARD_SIGNED_IN,
      minutes(10),
      { call: 'GetCloudPlaces' },
      HEARD_SIGNED_IN,
      { cloud: { turnsDown: 1 } },
      { call: 'GetCloudPlaces' },
      { cloud: { now: { name: 'Mara O.', avatar: 'avt_elsewhere' } } },
      minutes(15),
      ACCOUNT,
      { call: 'EndCloudPlace', with: { placeId: 'ses_missing' } },
      HEARD,
      { cloud: { renews: 'session_ended' } },
      minutes(15),
      ACCOUNT,
      { call: 'PutCloudEndingAside' },
      { call: 'PutCloudEndingAside' },
      ACCOUNT,
      { cloud: { renews: null } },
      ...signedIn(),
      ACCOUNT,
      { cloud: { renews: 'token_expired' } },
      minutes(10),
      { call: 'GetCloudSignInWays', refused: true },
      ACCOUNT,
      { call: 'SignOutOfCloud' },
      ACCOUNT,
      { cloud: { renews: null } },
      ...signedIn(),
      { call: 'GetCloudPlaces', keep: 'places' },
      { call: 'EndCloudPlace', with: { placeId: '$places.0.id' } },
      ACCOUNT,
      HEARD,
    ],
  },
  {
    name: 'the person’s Althar account among the settings a coordinator reads, only while accounts are on',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'read_settings', input: { section: 'althar/account' }, refused: true },
          { call: 'change_settings', input: { section: 'no/such', change: {}, why: 'To see.' }, refused: true },
          { say: 'Not there.' },
        ],
        [
          { call: 'read_settings', input: { section: 'account' } },
          { call: 'read_settings', input: { section: 'no/such' }, refused: true },
          { say: 'There.' },
        ],
      ],
    },
    steps: [...opened, said('Look at the settings'), goesBy, { accounts: true }, said('And now?'), goesBy],
  },
]
