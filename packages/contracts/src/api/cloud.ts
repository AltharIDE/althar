import { Schema } from 'effect'
import { RpcGroup } from 'effect/rpc'
import { OpenUnion } from '../versions/open'
import { call, ClientAuthority, command } from './rpc'

/*
 * Althar's own account, in Althar Cloud: who is signed in on this computer, and signing in. The app leads (direction C
 * of the cloud's screens): it asks the cloud for a short code and shows it; the browser, opened on the code's page,
 * signs the person in and only confirms the code; the app hears it and is signed in. No account is needed, and signing
 * in uploads nothing.
 */

/** Who is signed in, as their account says. */
export const CloudPerson = Schema.Struct({
  name: Schema.String,
  /** Their primary address. */
  email: Schema.String,
  /** Their handle on Althar, where the cloud gave one. */
  handle: Schema.optional(Schema.String),
})
export type CloudPerson = typeof CloudPerson.Type

/** This computer's Althar account: who is signed in, or nobody. */
export const CloudAccount = Schema.Struct({ person: Schema.NullOr(CloudPerson) })
export type CloudAccount = typeof CloudAccount.Type

/** How signing in stands. A newer home's state this client doesn't know reads as `unknown`. */
export const CloudSignInState = OpenUnion(
  'state',
  [
    /** Asking the cloud for a code. */
    Schema.Struct({ state: Schema.Literal('starting') }),
    /** The code to show, waiting on the browser: `page` to say, `link` to open with the code filled in, until `expiresAt`. */
    Schema.Struct({
      state: Schema.Literal('code'),
      code: Schema.String,
      page: Schema.String,
      link: Schema.String,
      expiresAt: Schema.String,
    }),
    /** Signed in. */
    Schema.Struct({ state: Schema.Literal('done'), person: CloudPerson }),
    /** The code ran out before the browser confirmed it: a new one is a new sign-in. */
    Schema.Struct({ state: Schema.Literal('expired') }),
    /** The person said in the browser that the code didn't match: nothing was signed in. */
    Schema.Struct({ state: Schema.Literal('stopped') }),
    /** Why it stopped, in a line. */
    Schema.Struct({ state: Schema.Literal('failed'), message: Schema.String }),
  ],
  'unknown',
)
export type CloudSignInState = typeof CloudSignInState.Type

/** Signing in to Althar Cloud and out of it: the person's own, so no socket may (`socket` unsaid). */
export const CloudApi = RpcGroup.make(
  call('GetCloudAccount', {}, CloudAccount),
  /** Starts signing in: its id, to ask how it stands. A sign-in already under way stops. */
  command('StartCloudSignIn', {}, Schema.Struct({ flowId: Schema.String, state: CloudSignInState })),
  call('GetCloudSignIn', { flowId: Schema.String }, CloudSignInState),
  command('CancelCloudSignIn', { flowId: Schema.String }, Schema.Void),
  /** Ends this computer's session with the cloud, and forgets it. Nothing else changes. */
  command('SignOutOfCloud', {}, Schema.Void),
).middleware(ClientAuthority)
