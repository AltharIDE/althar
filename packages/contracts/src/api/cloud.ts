import { Schema } from 'effect'
import { RpcGroup } from 'effect/rpc'
import { OpenLiterals, OpenUnion } from '../versions/open'
import { call, ClientAuthority, command } from './rpc'

/*
 * Althar's own account, in Althar Cloud: who is signed in on this computer, and signing in. The app leads (direction C
 * of the cloud's screens): it asks the cloud for a short code and shows it; the browser, opened on the code's page,
 * signs the person in and only confirms the code; the app hears it and is signed in. No account is needed, and signing
 * in uploads nothing.
 *
 * Signed in, the account is the person's to change from here, as Settings › Your account does: their name, handle and
 * picture, the ways they sign in, where they're signed in, and deleting it, thirty days after they ask. Nothing of it
 * is a shared workspace's: every call is the person's own (`ClientAuthority`, and `personal` in the runtime's call access).
 */

/** Who is signed in, as their account says. */
export const CloudPerson = Schema.Struct({
  /** Their account's id at the cloud, where it gave one: what a change that can't be taken back is bound to. */
  id: Schema.optional(Schema.String),
  name: Schema.String,
  /** Their primary address. */
  email: Schema.String,
  /** Their handle on Althar, where the cloud gave one. */
  handle: Schema.optional(Schema.String),
  /** Their picture, as a `data:` URL the window shows as it is; absent while they have none, or until it is fetched. */
  picture: Schema.optional(Schema.String),
  /** They asked for the account to be deleted: when it will be, unless they cancel it before. */
  deletion: Schema.optional(Schema.Struct({ dueAt: Schema.String })),
})
export type CloudPerson = typeof CloudPerson.Type

/**
 * This computer was signed out without the person choosing to: `elsewhere`, ended from another device (signed out
 * there, this computer removed, or the account gone), or `ran_out`, unused too long. Who was signed in, to say whose
 * account to sign in to again; when; and whether the person put the window's line about it aside. It goes once they
 * sign in again, or sign out of it themselves.
 */
export const CloudEnded = Schema.Struct({
  why: OpenLiterals(['elsewhere', 'ran_out'], 'unknown'),
  person: CloudPerson,
  at: Schema.String,
  aside: Schema.Boolean,
})
export type CloudEnded = typeof CloudEnded.Type

/** This computer's Althar account: who is signed in, or nobody; and, signed out without choosing to, why. */
export const CloudAccount = Schema.Struct({ person: Schema.NullOr(CloudPerson), ended: Schema.optional(CloudEnded) })
export type CloudAccount = typeof CloudAccount.Type

/** The accounts elsewhere a person may sign in with, as the cloud names them. */
export const CLOUD_PROVIDERS = ['github', 'google', 'apple'] as const
export const CloudProvider = Schema.Literals(CLOUD_PROVIDERS)
export type CloudProvider = typeof CloudProvider.Type

/** A passkey on the account: its id, the name it was given, when it was added, and when it last signed in, if it has. */
export const CloudPasskey = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  addedAt: Schema.String,
  lastUsedAt: Schema.optional(Schema.String),
})
export type CloudPasskey = typeof CloudPasskey.Type

/**
 * The ways the person signs in: a code mailed to their address, which always stays; their passkeys; the accounts
 * elsewhere they linked; and the page in their browser where a passkey is added.
 */
export const CloudSignInWays = Schema.Struct({
  email: Schema.NullOr(Schema.String),
  passkeys: Schema.Array(CloudPasskey),
  providers: Schema.Array(Schema.Struct({ provider: OpenLiterals(CLOUD_PROVIDERS, 'unknown'), linkedAt: Schema.String })),
  addPasskey: Schema.String,
})
export type CloudSignInWays = typeof CloudSignInWays.Type

/** How a sign-in was made, as the cloud says it. */
export const CloudSignInMethod = OpenLiterals(['passkey', 'email_code', ...CLOUD_PROVIDERS], 'unknown')

/**
 * Where the person is signed in: in one of their apps (this computer, another, a phone or a server's command line),
 * by the name it gave, or in a browser at althar.ai; how; since when; when it was last heard from; and whether it is
 * here.
 */
export const CloudPlace = Schema.Struct({
  id: Schema.String,
  via: OpenLiterals(['app', 'browser'], 'unknown'),
  /** The app's computer, by the name it gave; absent for a browser. */
  device: Schema.optional(Schema.String),
  /** How it signed in; absent where the cloud named a way this release doesn't know. */
  method: Schema.optional(CloudSignInMethod),
  signedInAt: Schema.String,
  lastSeenAt: Schema.String,
  here: Schema.Boolean,
})
export type CloudPlace = typeof CloudPlace.Type

/** The most a new picture can be: what the cloud takes (5 MB). */
export const CLOUD_PICTURE_BYTES = 5 * 1024 * 1024

/** How signing in stands. A newer workspace's state this client doesn't know reads as `unknown`. */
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

/**
 * Signing in to Althar Cloud and out of it, and the account signed in: the person's own, so no socket may (`socket`
 * unsaid), and this computer's, so only a window on it (`here`): a window paired with a workspace on another computer
 * keeps its own computer's account. What the cloud refuses comes back as `CloudRefused`, why in its code; signed out
 * meanwhile, as `signed_out`.
 */
export const CloudApi = RpcGroup.make(
  /** Who is signed in, as kept on this computer: no call to the cloud, so it answers at once, offline too. */
  call('GetCloudAccount', {}, CloudAccount, { here: true }),
  /** Starts signing in: its id, to ask how it stands. A sign-in already under way stops. */
  command('StartCloudSignIn', {}, Schema.Struct({ flowId: Schema.String, state: CloudSignInState }), { here: true }),
  call('GetCloudSignIn', { flowId: Schema.String }, CloudSignInState, { here: true }),
  command('CancelCloudSignIn', { flowId: Schema.String }, Schema.Void, { here: true }),
  /** Ends this computer's session with the cloud, and forgets it. Nothing else changes. */
  command('SignOutOfCloud', {}, Schema.Void, { here: true }),
  /** Puts the window's line about a sign-in that ended without the person choosing to aside; the account still says it. */
  command('PutCloudEndingAside', {}, Schema.Void, { here: true }),
  /** Changes the person's name, handle or both, as the cloud keeps them: who they are now. */
  command('ChangeCloudProfile', { name: Schema.optional(Schema.String), handle: Schema.optional(Schema.String) }, CloudPerson, {
    here: true,
  }),
  /** Makes a picture the person's, as the cloud keeps it (cropped square): who they are now. */
  command(
    'SetCloudPicture',
    {
      mediaType: Schema.Literals(['image/png', 'image/jpeg', 'image/webp']),
      bodyBase64: Schema.String.check(Schema.isMaxLength(Math.ceil(CLOUD_PICTURE_BYTES / 3) * 4)),
    },
    CloudPerson,
    { here: true },
  ),
  command('RemoveCloudPicture', {}, CloudPerson, { here: true }),
  call('GetCloudSignInWays', {}, CloudSignInWays, { here: true }),
  /**
   * Removes a passkey, once the person proved it is them lately (`ConfirmCloudIdentity`). `account`, where the window
   * had it, is the account it was asked of: refused, and nothing done, where this computer is signed in to another now.
   */
  command('RemoveCloudPasskey', { passkeyId: Schema.String, account: Schema.optional(Schema.String) }, Schema.Void, { here: true }),
  /** Unlinks an account elsewhere, once the person proved it is them lately; `account` as for a passkey. */
  command('UnlinkCloudProvider', { provider: CloudProvider, account: Schema.optional(Schema.String) }, Schema.Void, { here: true }),
  call('GetCloudPlaces', {}, Schema.Array(CloudPlace), { here: true }),
  /** Signs the person out wherever that is: another computer, a phone, a browser. Here is `SignOutOfCloud`. */
  command('EndCloudPlace', { placeId: Schema.String }, Schema.Void, { here: true }),
  /**
   * Opens the cloud's page in the person's browser where they prove it is them with a passkey, for this computer's
   * session, for ten minutes: the page, to open again.
   */
  command('ConfirmCloudIdentity', {}, Schema.Struct({ page: Schema.String }), { here: true }),
  /**
   * Asks for the account to be deleted in thirty days, once the person proved it is them lately: when it will be.
   * `account` as for a passkey, so it is never another's that is deleted.
   */
  command('ScheduleCloudDeletion', { account: Schema.optional(Schema.String) }, Schema.Struct({ dueAt: Schema.String }), { here: true }),
  command('CancelCloudDeletion', {}, Schema.Void, { here: true }),
).middleware(ClientAuthority)
