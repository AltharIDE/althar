/*
 * What the runner asks of an app's driver (electron.ts, native.ts): launch the app on a seeded profile, take a
 * scenario's steps in it, say which of its processes are which, and close it. The runner samples between the steps.
 */

import type { Proc } from './memory'
import type { Step } from './scenarios'

/** What the runtime runs on: the program, its Node's and V8's versions, and whether V8 compresses its pointers there. */
export interface Engine {
  readonly on: string
  readonly node: string
  readonly v8: string
  readonly pointerCompression: boolean
}

export interface Driver {
  /**
   * Launches the app on the profile, its window at the run's size, and waits until it takes input; in ms from the launch,
   * where the app says: until its window showed (`window`), and until its first screen showed as itself and the window
   * was still (`ready`), the same moment on both apps.
   */
  readonly launch: () => Promise<Readonly<Record<string, number>>>
  /** The app's first process, whose tree is sampled. */
  readonly root: () => number
  /** Whether a process is the runtime, left out with everything under it. */
  readonly runtime: (one: Proc) => boolean
  /** What the runtime runs on, where it can be told. */
  readonly engine: () => Promise<Engine | undefined>
  /** What the app says each of its processes is, by its id, where it says. */
  readonly roles: () => Promise<ReadonlyMap<number, string>>
  /** Takes `steps`, each waited for until the window is still; how long they took, in ms. */
  readonly take: (steps: ReadonlyArray<Step>) => Promise<number>
  /** Saves what the window shows, as a PNG, where the app can. */
  readonly shot: (path: string) => Promise<void>
  /** Closes the app, and everything it started. */
  readonly close: () => Promise<void>
}

/** A step the app's driver can't take yet: the run measures what it can, and says so, or fails. */
export interface CannotTake extends Error {
  readonly cannot: Step
}

export const cannotTake = (step: Step, why: string): CannotTake => Object.assign(new Error(why), { cannot: step })

export const isCannotTake = (error: unknown): error is CannotTake => error instanceof Error && 'cannot' in error
