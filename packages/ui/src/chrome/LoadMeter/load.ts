import { words } from '@althar/words'

import type { Brand } from '../../foundations/brands/brands'
import { MemoryPressure, unreachable } from '../../foundations/vocabulary'

/*
 * What a readout of this computer's load is given, measured and formatted
 * by the consumer: the whole of it, Althar's work's part, and each piece of
 * that work's share. And how it is drawn in steps, held still through small
 * changes.
 */

/**
 * One piece of Althar's work, and its share of this computer: a task's agents
 * and runs, a project's coordinator, a run of its default branch, or Althar
 * itself.
 */
export interface LoadRow {
  id: string
  /** What it is, as the person knows it: the task's title, the project's coordinator, or Althar. */
  title: string
  /** The project it is in; none for Althar itself. */
  project?: string
  /** Whether the row opens its work: Althar itself has none to open. */
  opens?: boolean
  /** The agent leading it, by name; none for a run. */
  agent?: string
  mark?: Brand
  /** Its share of all the CPU, 0 to 1. */
  cpu: number
  /** The memory it holds, formatted: 1.8 GB. */
  memory: string
  /** How many processes it is, with everything it started. */
  processes: number
}

/** A reading of the CPU, 0 to 1: all of it, and Althar's work's part. */
export interface LoadPoint {
  cpu: number
  work: number
}

export interface LoadGlance {
  /** All the CPU in use, 0 to 1, across every core. */
  cpu: number
  /** Althar's work's part of `cpu`; null where it can't be known. */
  work: number | null
  /** Memory in use, 0 to 1, without what the system keeps as cache. */
  memory: number
  /** Althar's work's part of `memory`; null where it can't be known. */
  workMemory: number | null
  /** Memory in use and all of it, formatted: 21.4 GB, 32 GB. */
  memoryUsed: string
  memoryTotal: string
  /** Swap, where the computer has any: how much of it is in use, 0 to 1, and that and all of it, formatted. */
  swap?: { share: number; used: string; total: string } | undefined
  /** Null where the system doesn't say. */
  pressure: MemoryPressure | null
  /** Althar's work, most CPU first; empty when none runs, null where it can't be known. */
  rows: readonly LoadRow[] | null
  /** The last readings, oldest first, the last of them this one. */
  history: readonly LoadPoint[]
}

/** Why fewer agents than the person's number may work for now: this computer's memory, or its CPU, is under pressure. */
export type AgentsWhy = 'memory' | 'cpu'

/**
 * The agents this computer runs at once, as they stand: how many are at work
 * of the person's number, how many may work for now, fewer while the computer
 * is under load, and why, and how many tasks wait for one.
 */
export interface LoadAgents {
  busy: number
  /** The person's number, Agents at once, or the default. */
  configured: number
  /** How many may work for now: `configured`, or fewer while the computer is under load. */
  atOnce: number
  /** Why fewer, while it is. */
  why: AgentsWhy | null
  waiting: number
  /** Besides `busy`, the agents at work on the workspace's workers: they take none of this computer's places. */
  onWorkers?: number | undefined
}

/**
 * Where one of the workspace's workers stands: at work, on as many tasks as its own number lets, free for the next, not ready
 * for one (its own check found its agents' sandbox, or every agent signed in there, can't start), out of memory or disk
 * space, or not connected.
 */
export type WorkerState = 'working' | 'free' | 'unready' | 'full' | 'offline'

/** One of the workspace's workers, as the peek lists it under the workspace's own readings. */
export interface LoadWorker {
  id: string
  /** As the person knows it: Linux worker 3f9a2c. */
  name: string
  state: WorkerState | 'updating'
  /** How busy it is against its own number, where it says: the workspace's tasks at work there, and how many it takes at once. */
  agents?: { running: number; atOnce: number }
  /** Its CPU in use, 0 to 1, where it reports it. */
  cpu?: number
  /** Its memory in use, 0 to 1, where it reports it. */
  memory?: number
  /** Offline: since when, in words (12m ago). */
  away?: string
  /** Not ready: why, in words (Claude Code couldn’t start). */
  why?: string
  /** An update waits to start there, once its tasks are done: it takes no new task meanwhile. */
  updateNext?: true
}

/** Fewer than the number may work for now, and why; null while as many may as it says. */
export const fewerOf = ({ atOnce, configured, why }: Pick<LoadAgents, 'atOnce' | 'configured' | 'why'>) =>
  why !== null && atOnce < configured ? { atOnce, why } : null

/** Until when fewer may work: “until memory frees up”. */
export const freesUpWords = (why: AgentsWhy) => words.kit.chrome.load.freesUp(why)

/** Fewer for now, and until when, as the peek and the slider say it: “1 at a time until memory frees up”. */
export const fewerWords = (atOnce: number, why: AgentsWhy) => words.kit.chrome.load.fewer(atOnce, why)

/** A task held back by it, as Up next and the task say it: “Held back until memory frees up”. */
export const heldBackWords = (why: AgentsWhy) => words.kit.chrome.load.heldBack(why)

const clamp = (n: number) => Math.min(1, Math.max(0, n))

/** Whether memory is short enough to say: a Mac compressing it or moving it to disk. */
export const strained = (pressure: MemoryPressure | null): pressure is MemoryPressure.Warning | MemoryPressure.Critical => {
  switch (pressure) {
    case null:
    case MemoryPressure.Normal:
      return false
    case MemoryPressure.Warning:
    case MemoryPressure.Critical:
      return true
    default:
      return unreachable(pressure)
  }
}

/** A share, 0 to 1, as a whole percent. */
export const percent = (share: number) => Math.round(clamp(share) * 100)

/** How many steps a meter has. */
export const STEPS = 5

/** How far past the middle between two steps a share must go to change step: a fifth of a step, four points of the load in five steps. */
const MARGIN = 0.2

/**
 * How many of `of` steps a share lights, held at `held` until the share is
 * well past the next step or well under it: a load sitting on the line
 * between two steps doesn't flick between them.
 */
export const heldSteps = (share: number, of: number, held: number | null): number => {
  const exact = clamp(share) * of
  return held !== null && Math.abs(exact - held) < 0.5 + MARGIN ? held : Math.round(exact)
}
