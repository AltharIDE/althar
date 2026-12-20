import type { LabThread } from './threads.ts'

/*
 * Threads started on the page, newest first, with what each was first told:
 * the list shows them at once, and the fake runtime reads them as it reads
 * the others, their agent at work on those first words.
 */

let started: ReadonlyArray<LabThread> = []
const listeners = new Set<() => void>()

export const startedThreads = {
  get: () => started,
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
}

/** What a thread started on the page was first told, by its id. */
export const firstWords = new Map<string, string>()

/** Starts a thread from what the person wrote: named by it, its agent at work on it at once. */
export const startThread = (words: string, area?: string): LabThread => {
  const id = `th_new_${Date.now()}`
  const trimmed = words.trim().replace(/[.?!]$/, '')
  const title = trimmed.length > 44 ? `${trimmed.slice(0, 42).replace(/\s+\S*$/, '')}…` : trimmed
  const thread: LabThread = {
    id,
    taskId: `t_${id}`,
    title: area ?? title,
    area: area ?? title.split(' ')[0] ?? title,
    ink: 'sand' as LabThread['ink'],
    standing: 'working',
    last: 0,
    kept: 0,
    at: 'Just started.',
    next: null,
    decided: [],
    open: [],
    yours: null,
    doing: 'Thinking it through',
    wakes: null,
    made: [],
    items: () => [],
  }
  started = [thread, ...started]
  firstWords.set(id, words.trim())
  for (const listener of listeners) listener()
  return thread
}
