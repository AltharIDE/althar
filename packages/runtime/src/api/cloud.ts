import type { ApiHandlers } from '@althar/contracts'
import { Effect } from 'effect'

import { CloudAccount } from '../connections/cloudAccount'

/** This computer's Althar account, in Althar Cloud: who is signed in, signing in by a code the browser confirms, and out. */
export const cloudHandlers = Effect.gen(function* () {
  const cloud = yield* CloudAccount
  return {
    GetCloudAccount: () => cloud.account,
    StartCloudSignIn: () => cloud.start,
    GetCloudSignIn: ({ flowId }) => cloud.get(flowId),
    CancelCloudSignIn: ({ flowId }) => cloud.cancel(flowId),
    SignOutOfCloud: () => cloud.signOut,
  } satisfies Partial<ApiHandlers>
})
