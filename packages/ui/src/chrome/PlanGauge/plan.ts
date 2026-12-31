import type { Brand } from '../../foundations/brands/brands'

/*
 * Plan usage as the bar's gauge and its peek draw it, in the consumer's
 * words: each agent by the account work would start on, the one with the most
 * room, and that account's tightest window; then, opened, every account and
 * window. The consumer ranks the agents, least room first, and words the
 * times and windows.
 */

/** One window of an account, as the share left. */
export interface PlanWindow {
  id: string
  /** The window, as a row names it: 5 hours, Week, Opus week. */
  label: string
  /** 0 to 100. */
  left: number
  /** When it resets, as the consumer words a time: 14:00, Mon 09:00. */
  until: string | null
  /**
   * The end of the window's row, short: the time left ("in 2h 10m"), the time it reset where it has and no one has read it
   * since, or that the provider gave no time. Absent: `until`.
   */
  resets?: string
  /** The same in full, on hover or a press: "Resets Fri 09:00 · in 2h 10m", "Reset at 14:00 · not checked since". */
  resetsTitle?: string
  /** What stands where the bar would, for a window that has reset: "not checked since". */
  note?: string
  /** How far through the window now is, 0 to 100: only where its start and reset are both known. */
  elapsed?: number
  /** It has reset since it was read: how much of it is used no one has said yet, so no figure or bar, and never an empty limit. */
  unread?: boolean
  /** From before it ran out, or, `false`, what ran out itself, said since the last reading: drawn quieter or not, whatever its account is. */
  quiet?: boolean
}

export interface PlanAccount {
  id: string
  /** Named only where the agent has several accounts. */
  name: string | null
  /** How old its numbers are, only where they are old: Last read 2 hours ago. */
  age: string | null
  /** Why its numbers are missing or old, in one short line. */
  fault: string | null
  /** Its windows are the last good reading, which a read since failed to renew: drawn quieter, with how old they are. */
  stale?: boolean
  /** Its sign-in has gone: no work starts on it until it is signed in again. */
  signedOut?: boolean
  /** Why nothing reads its usage, where nothing does: on hover, never a line of its own. */
  noReading?: string
  windows: readonly PlanWindow[]
}

/** An agent, by the account work on it would start on: its room is that account's tightest window. */
export interface PlanAgent {
  id: string
  name: string
  brand?: Brand
  /** 0 to 100. */
  left: number
  /** The window that figure is of, as a sentence names it: five-hour limit, weekly Opus limit. */
  limit: string
  until: string | null
  /** How far through that window now is, 0 to 100, where known. */
  elapsed?: number
  /** That account's name, where the agent has several. */
  account: string | null
  /** Every account read: the one work would start on first, then the rest tightest first, signed out last. */
  accounts: readonly PlanAccount[]
  /** Why every account's numbers are missing or old, where it is the same for all: said once, above them, and not under each. */
  fault?: string
  /**
   * Why no work can start on it: Signed out. It has no figure: this is said
   * in place of one, and the gauge and the peek's level go by the agents that can run.
   */
  stopped?: string
  /**
   * Why it has no figure, though work can start on it: every window read of
   * it has reset since, and how much of them is used no one has said yet. Reset
   * since last check. Said in place of a figure, as `stopped` is, with each
   * account's age and why it wasn't read again in the detail.
   */
  unread?: string
  /**
   * Its plan is signed in and can run, but nothing reads how much of it is
   * left (OpenCode Go without an OpenCode Console sign-in): Connected. Said
   * in place of a figure, with why on hover.
   */
  connected?: string
  /** No reading says how much of it is left, though it may be known to be out: shown only when asked for, and never the gauge's figure. */
  unmetered?: boolean
  /** A sign-in that stops it is put right from the row: a button beside it, which the peek's `onSignIn` answers. */
  signIn?: boolean
}

/** The agent with least room that work can start on, of those with a figure: the figure that counts. */
export const firstRunning = (agents: readonly PlanAgent[]): PlanAgent | undefined =>
  agents.find(
    (agent) => agent.stopped === undefined && agent.unread === undefined && agent.connected === undefined && agent.unmetered !== true,
  )

/** Under this share left, the gauge is in full ink. */
export const SAY_UNDER = 10

/** How many of the gauge's five steps a share left lights: the share used, a step lit as soon as it is begun. */
export const stepsUsed = (left: number, steps: number): number =>
  Math.min(steps, Math.max(0, Math.ceil(((100 - left) / 100) * steps - 0.001)))

/** How far a plan window has run down: the share left, deeper in ink as it goes. */
export enum UsageTone {
  /** More than half is left. */
  Plenty = 'plenty',
  Half = 'half',
  Low = 'low',
  Critical = 'critical',
  Last = 'last',
}

/** The tone of a window with `left` percent of it left. */
export const usageTone = (left: number): UsageTone => {
  if (left <= 5) return UsageTone.Last
  if (left <= 10) return UsageTone.Critical
  if (left <= 25) return UsageTone.Low
  if (left <= 50) return UsageTone.Half
  return UsageTone.Plenty
}
