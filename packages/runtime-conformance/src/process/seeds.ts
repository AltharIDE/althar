import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { freshProfile, openedProfile, startupOpened } from './openedProfile'
import { interruptedProfile } from './interruptedProfile'
import { waitingProfile } from './waitingProfile'

/*
 * The profiles a run starts on, each made once for the process and copied for every runtime, so the ids of what is in
 * one are the same in both.
 */

const makers = {
  /** No profile: the runtime makes its own. */
  empty: undefined,
  /** One the TypeScript runtime opened and left as it made it: for a runtime that opens no profile of its own. */
  fresh: freshProfile,
  /** 24 projects, 1,200 tasks and their threads, 48 of the tasks open, which the TypeScript runtime opened. */
  startup: startupOpened,
  /** One the TypeScript runtime opened: two projects, tasks open, abandoned and set aside, notes, a canvas and two presets. */
  opened: openedProfile,
  /** The same, with what agents would have left waiting on the person: plans, drafts, changes to an issue, a model moved. */
  waiting: waitingProfile,
  /** That one, as Althar left it where it stopped in the middle of making a folder and of sending those drafts. */
  interrupted: interruptedProfile,
} satisfies Readonly<Record<string, ((folder: string) => Promise<string>) | undefined>>

export type Seed = keyof typeof makers

const made = new Map<Seed, Promise<string>>()

/** The seed's profile, to copy; undefined for none. */
export const seeded = (seed: Seed): Promise<string> | undefined => {
  const make = makers[seed]
  if (make === undefined) return undefined
  const before = made.get(seed)
  if (before !== undefined) return before
  const profile = make(mkdtempSync(join(tmpdir(), `althar-seed-${seed}-`)))
  made.set(seed, profile)
  return profile
}
