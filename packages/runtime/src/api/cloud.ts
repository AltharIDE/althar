import { codedError, type ApiHandlers } from '@althar/contracts'
import { Effect } from 'effect'

import { CloudAccount, type CloudRefusal } from '../connections/cloudAccount'

/** What the cloud refused, or couldn't be asked, as the window says it: `CloudRefused`, why in its code. */
const said = <A, R>(effect: Effect.Effect<A, CloudRefusal, R>) =>
  Effect.mapError(effect, (refusal) =>
    codedError({ _tag: 'CloudRefused', why: refusal.why, ...(refusal.handle === undefined ? {} : { handle: refusal.handle }) }),
  )

/**
 * This computer's Althar account, in Althar Cloud: who is signed in, signing in by a code the browser confirms, and
 * out; and, signed in, the account itself: the profile and picture, the ways in, where they're signed in, and deleting it.
 */
export const cloudHandlers = Effect.gen(function* () {
  const cloud = yield* CloudAccount
  return {
    GetCloudAccount: () => cloud.account,
    StartCloudSignIn: () => cloud.start,
    GetCloudSignIn: ({ flowId }) => cloud.get(flowId),
    CancelCloudSignIn: ({ flowId }) => cloud.cancel(flowId),
    SignOutOfCloud: () => cloud.signOut,
    PutCloudEndingAside: () => cloud.putEndingAside,
    ChangeCloudProfile: ({ name, handle }) =>
      said(cloud.changeProfile({ ...(name === undefined ? {} : { name }), ...(handle === undefined ? {} : { handle }) })),
    SetCloudPicture: ({ bodyBase64 }) => said(cloud.setPicture(Buffer.from(bodyBase64, 'base64'))),
    RemoveCloudPicture: () => said(cloud.removePicture),
    GetCloudSignInWays: () => said(cloud.ways),
    RemoveCloudPasskey: ({ passkeyId, account }) => said(cloud.removePasskey(passkeyId, account)),
    UnlinkCloudProvider: ({ provider, account }) => said(cloud.unlinkProvider(provider, account)),
    GetCloudPlaces: () => said(cloud.places),
    EndCloudPlace: ({ placeId }) => said(cloud.endPlace(placeId)),
    ConfirmCloudIdentity: () => said(cloud.confirm),
    ScheduleCloudDeletion: ({ account }) => said(cloud.scheduleDeletion(account)),
    CancelCloudDeletion: () => said(cloud.cancelDeletion),
  } satisfies Partial<ApiHandlers>
})
