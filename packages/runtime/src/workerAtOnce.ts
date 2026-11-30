import type { WorkerCapacity } from '@althar/contracts'

import type { AtOnce } from './Busy'
import { type AtOnceDefault, atOnceFor, clamp, MEMORY_EACH, MEMORY_KEPT } from './atOnce'

/*
 * How many of the home's tasks one of its workers runs at once (DEV-289): its own number, as the person set it in
 * Settings › Computers, else a default worked out from its own cores and memory as this computer's is (atOnce.ts). A
 * worker of an older release runs one task at a time, whatever the number. Tasks on a worker take none of this computer's
 * places: the worker's number is what holds them back, counted as this computer's is, by the tasks whose agents are at work
 * there (Busy.ts). A task whose agents are idle, finished or stopped takes no place there, whatever folder it still has open.
 */

/** The settings key a worker's own number is kept under, by its id; none is kept for its default. */
export const workerAtOnceKey = (workerId: string) => `agents_at_once:${workerId}`

const MIB_PER_GB = 1024

/**
 * A worker's default and what it came from: its cores, and all the memory its runs may use. A worker that doesn't say its
 * memory in all (an older release says only what is free) has it worked out from what is free, with what the tasks it runs
 * take back on: the default then moves a little with what runs there. One that says nothing of itself takes one task.
 */
export const workerDefault = (capacity: WorkerCapacity | undefined, running = 0): AtOnceDefault => {
  if (capacity === undefined) return { count: 1, cores: 0, memory: 0, byCores: 1, byMemory: 1 }
  const memoryMib = capacity.totalMemoryMib ?? capacity.freeMemoryMib + (MEMORY_KEPT + Math.max(0, running) * MEMORY_EACH) * MIB_PER_GB
  return atOnceFor({ cores: capacity.cpuCores, memory: memoryMib * 1024 * 1024 })
}

/** A worker's number: the person's own where kept, else its default. */
export const workerAtOnceOf = (own: number | null, machine: AtOnceDefault): AtOnce => ({ count: own ?? machine.count, own, machine })

/** A kept number as the store has it, within what may be at once; null where none is kept, or it can't be read. */
export const ownOf = (value: string | undefined) => (value === undefined || !/^\d+$/.test(value) ? null : clamp(Number(value)))
