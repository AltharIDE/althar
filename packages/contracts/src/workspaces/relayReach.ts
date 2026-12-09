import { Schema } from 'effect'

import { OpenLiterals } from '../versions/open'

/*
 * Reach this computer from anywhere: whether phones and other computers reach the workspace through Althar's relay when
 * they're away from its network, as its window shows it. A desktop's own workspace switches it from the window
 * (switchable), and signing in turns it on; a host's relay is configured on the host. Whatever stands in its way, the
 * workspace's own network is as it was: only reaching it from away stops.
 */

/**
 * How it stands. off: not wanted. connecting: getting this computer's pass, or linking to the relay. on: linked.
 * signed_out: wanted, but this computer isn't signed in to Althar, so it has no pass. copied: another computer linked
 * with this one's relay key and took its place. stopped: Althar Cloud or the relay refused it for another reason, which
 * `problem` says.
 */
export const RelayReachState = OpenLiterals(['off', 'connecting', 'on', 'signed_out', 'copied', 'stopped'], 'unknown')
export type RelayReachState = typeof RelayReachState.Type

/** Why a relay that was on stopped with its sign-in: the sign-in here ran out, or this computer was unlinked elsewhere. */
export const RelayStoppedWhy = OpenLiterals(['lapsed', 'removed'], 'unknown')
export type RelayStoppedWhy = typeof RelayStoppedWhy.Type

/** A paired device that couldn't reach the workspace away from its network, with no relay to try, and said so once back. */
export const RelayMissed = Schema.Struct({
  deviceId: Schema.String,
  /** The name it gave itself pairing. */
  name: Schema.String,
  /** When it tried, by its clock, in ms. */
  at: Schema.Int,
})
export type RelayMissed = typeof RelayMissed.Type

export const RelayReach = Schema.Struct({
  /** The window can turn it on and off: a desktop's own workspace. */
  switchable: Schema.Boolean,
  /** Wanted on. */
  on: Schema.Boolean,
  state: RelayReachState,
  /** Signed out, where it was on before: why it stopped. */
  why: Schema.optional(RelayStoppedWhy),
  /** What stands in its way, in a line: the relay unreached while it connects, or why it was refused. */
  problem: Schema.optional(Schema.String),
  /** The last device that couldn't reach the workspace from away, while it wasn't on. */
  missed: Schema.optional(RelayMissed),
})
export type RelayReach = typeof RelayReach.Type
