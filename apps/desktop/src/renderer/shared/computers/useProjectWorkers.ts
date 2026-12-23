import { useQuery } from '@tanstack/react-query'

import type { ProjectWorker } from '@althar/contracts'

import { useServices } from '../../data/Services'

/** The project's workers as the window last read them, by project, kept across launches: none read yet included. */
const KEPT = 'althar.projectWorkers.'

const keptOf = (projectId: string): ReadonlyArray<ProjectWorker> | undefined => {
  try {
    const kept: unknown = JSON.parse(window.localStorage.getItem(KEPT + projectId) ?? 'null')
    return Array.isArray(kept) ? (kept as ReadonlyArray<ProjectWorker>) : undefined
  } catch {
    return undefined
  }
}

const keep = (projectId: string, workers: ReadonlyArray<ProjectWorker>) => {
  try {
    window.localStorage.setItem(KEPT + projectId, JSON.stringify(workers))
  } catch {
    // Kept or not, the read itself stands.
  }
}

export interface ProjectWorkers {
  /** As last read; null where this computer has never read them, its first read on its way or failed. */
  readonly workers: ReadonlyArray<ProjectWorker> | null
  /** As the workspace said them since this view showed; until then the list is the one kept, which places nothing. */
  readonly confirmed: boolean
  /** The latest read failed: it is tried again in a moment. */
  readonly failed: boolean
}

/**
 * The project's workers as the workspace lists them now (ADR-103), each with what its own check found and what the project
 * needs that it lacks: read every few seconds while shown, one read for every view of the project. What shows them, a
 * plan's Runs on above all, draws at once from the last list read, kept for the session and across launches, and the
 * workspace's own read confirms or replaces it as it lands: it never waits on the workspace to appear.
 */
export const useProjectWorkersRead = (projectId: string | undefined): ProjectWorkers => {
  const { client } = useServices()
  const read = useQuery({
    queryKey: ['project-workers', projectId],
    queryFn: async () => {
      const workers = await client.listProjectWorkers({ projectId: projectId ?? '' })
      if (projectId !== undefined) keep(projectId, workers)
      return workers
    },
    enabled: projectId !== undefined,
    retry: false,
    refetchInterval: 5000,
    gcTime: Infinity,
    // As last read, until the workspace says how they stand now: read again at once all the same, each time a view shows them.
    initialData: () => (projectId === undefined ? undefined : keptOf(projectId)),
    initialDataUpdatedAt: 0,
    staleTime: 0,
  })
  return {
    workers: read.data ?? null,
    confirmed: read.data !== undefined && read.isFetchedAfterMount && !read.isError,
    failed: read.isError,
  }
}

const NONE: ReadonlyArray<ProjectWorker> = []

/** The project's workers as last read, none where none were ever read. */
export const useProjectWorkers = (projectId: string | undefined): ReadonlyArray<ProjectWorker> =>
  useProjectWorkersRead(projectId).workers ?? NONE
