import { words } from '@althar/words'
import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'

import type { Load, LoadShare } from '@althar/contracts'
import { type LoadAgents, type LoadGlance, type LoadMeterText, type LoadRow, type LoadWorker } from '@althar/ui/chrome'
import { MemoryPressure, Room } from '@althar/ui/foundations'

import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { brandOf } from '../../shared/models/agents'
import { usePlaces } from '../../shared/computers/usePlaces'
import { loadWorkerOf, useWorkers } from '../../shared/computers/useWorkers'
import { usePreferences } from '../../shared/window/usePreferences'
import { useWindowWorkspace } from '../workspaces/windowWorkspace'

/*
 * How hard this computer works, for the meter in the window's bar: the
 * runtime's reading (`GetLoad`), asked for every three seconds while the
 * person keeps the meter on and the window is in view, and never otherwise.
 * The trace in its peek isn't made of these asks: while the meter is on, the
 * runtime reads the computer on its own every three seconds, a window in view
 * or not (the app tells it as `showLoad` changes), and keeps two minutes of
 * it, so the peek opens onto the time before it. Beside CPU and memory the
 * peek shows this computer's agents (`usePlaces`), and under them the home's
 * workers (`useWorkers`), each read alongside, so they are there as it opens.
 * Turned off, in Settings or the peek's switch, for every window, nothing is
 * read. A row of the peek opens its work: a task's thread, a project's
 * conversation for its coordinator, its front for its default branch
 * running; a worker's row opens it in Settings › Computers. It is the
 * window's home it reads, so it goes by that home's name: This Mac, or
 * studio in a window on that home.
 */

/** How often the meter reads again while it shows. */
export const EVERY = 3_000

/** How many readings the peek's trace has room for: two minutes of them, as the runtime keeps. */
export const SLOTS = 40

export const text = {
  ...words.app.projects.load,
  /** The meter's words for the home it reads, by its name. */
  meter: (machine: string): Partial<LoadMeterText> => words.app.projects.load.meter(machine),
}

const GB = 1024 ** 3
const MB = 1024 ** 2

/** Memory as macOS shows it, in units of 1024: 19.5 GB, 32 GB, 640 MB; anything at all reads as 1 MB, and none as 0 MB. */
export const memoryOf = (bytes: number): string => {
  if (bytes >= GB) return text.gigabytes(Number((bytes / GB).toFixed(1)))
  return text.megabytes(bytes > 0 ? Math.max(1, Math.round(bytes / MB)) : 0)
}

const pressureOf = (pressure: Load['pressure']): MemoryPressure | null => {
  switch (pressure) {
    case 'normal':
      return MemoryPressure.Normal
    case 'warning':
      return MemoryPressure.Warning
    case 'critical':
      return MemoryPressure.Critical
    default:
      return null
  }
}

/** A piece of work's row, by what it is: a task, a project's coordinator, or its default branch. */
const idOf = (share: LoadShare) => (share.taskId === null ? `${share.kind} ${share.projectId}` : `task ${share.taskId}`)

const titleOf = (share: LoadShare) => share.title ?? (share.kind === 'coordinator' ? text.coordinator : text.defaultBranch)

/** The runtime's reading, as the meter draws it. */
export const glanceOf = (load: Load): LoadGlance => {
  const { shares, althar } = load
  const memory = load.memoryTotal > 0 ? Math.min(1, load.memoryUsed / load.memoryTotal) : 0
  const sum = (part: (share: { cpu: number; memory: number }) => number) =>
    shares === null ? null : shares.reduce((all, share) => all + part(share), althar === null ? 0 : part(althar))
  const work = sum((share) => share.cpu)
  const held = sum((share) => share.memory)
  const own: LoadRow | null =
    althar === null
      ? null
      : { id: 'althar', title: text.althar, opens: false, cpu: althar.cpu, memory: memoryOf(althar.memory), processes: althar.processes }
  const rows =
    shares?.map((share): LoadRow => {
      const mark = share.agent === null ? undefined : brandOf(share.agent.id)
      return {
        id: idOf(share),
        title: titleOf(share),
        project: share.project,
        ...(share.agent === null ? {} : { agent: share.agent.name }),
        ...(mark === undefined ? {} : { mark }),
        cpu: share.cpu,
        memory: memoryOf(share.memory),
        processes: share.processes,
      }
    }) ?? null
  // Althar's own row among its work's, by its CPU, as the runtime orders them.
  const at = own === null || rows === null ? -1 : rows.findIndex((row) => row.cpu < own.cpu)
  return {
    cpu: load.cpu,
    work: work === null ? null : Math.min(load.cpu, work),
    memory,
    workMemory: held === null || load.memoryTotal <= 0 ? null : Math.min(memory, held / load.memoryTotal),
    memoryUsed: memoryOf(load.memoryUsed),
    memoryTotal: memoryOf(load.memoryTotal),
    ...(load.swap === undefined || load.swap.total <= 0
      ? {}
      : {
          swap: {
            share: Math.min(1, load.swap.used / load.swap.total),
            used: memoryOf(load.swap.used),
            total: memoryOf(load.swap.total),
          },
        }),
    pressure: pressureOf(load.pressure),
    rows: own === null || rows === null ? rows : at < 0 ? [...rows, own] : [...rows.slice(0, at), own, ...rows.slice(at)],
    history: load.history,
  }
}

export interface LoadModel {
  /** What the meter draws; null while it is off, or before the first reading. */
  readonly glance: LoadGlance | null
  /** This computer's agents, beside CPU and memory in the peek; null where they can't be read. */
  readonly agents: LoadAgents | null
  /** The home's workers, under its readings in the peek; null where it has none to say, or they can't be read. */
  readonly workers: readonly LoadWorker[] | null
  /** Opens a worker in Settings › Computers, by its id. */
  readonly openWorker: (id: string) => void
  /** Opens a piece of work from its row, by its id. */
  readonly open: (id: string) => void
  /** Takes the meter out of the bar, as Settings would. */
  readonly hide: () => void
  /** Its words for the window's home, by its name. */
  readonly text: Partial<LoadMeterText>
}

/**
 * Used by the bar itself, and asks only once a project is read: the bar is
 * there while the projects are still being read, but with none, the first
 * screen takes the window and has no bar, so nothing asks.
 */
export const useLoad = (projects: boolean): LoadModel => {
  const { client } = useServices()
  const navigate = useNavigate()
  const { preferences, read, set } = usePreferences()
  const on = read && preferences.showLoad && projects
  const reading = useQuery({
    queryKey: ['load'],
    queryFn: () => client.getLoad(),
    enabled: on,
    // Only while the window is in view: hidden, it isn't read at all.
    refetchInterval: EVERY,
    refetchIntervalInBackground: false,
    staleTime: 0,
    retry: false,
  })
  const load = on ? reading.data : undefined
  const agents = usePlaces(on)
  const workers = useWorkers(on)
  // The agents a worker couldn't start, named as this home names them.
  const workspaceAgents = useQuery({ ...reads(client).status(), enabled: on }).data?.agents
  const home = useWindowWorkspace()

  const open = (id: string) => {
    const share = load?.shares?.find((one) => idOf(one) === id)
    if (share === undefined) return
    if (share.threadId !== null) void navigate({ to: '/threads/$threadId', params: { threadId: share.threadId } })
    else if (share.kind === 'coordinator')
      void navigate({ to: '/projects/$projectId', params: { projectId: share.projectId }, search: { room: Room.Talk } })
    else void navigate({ to: '/projects/$projectId', params: { projectId: share.projectId } })
  }

  return {
    glance: load === undefined ? null : glanceOf(load),
    agents,
    workers:
      workers === null
        ? null
        : workers.workers.map((worker) => loadWorkerOf(worker, (id) => workspaceAgents?.find((agent) => agent.id === id)?.name ?? id)),
    openWorker: (id) => void navigate({ to: '/settings/$section', params: { section: 'computers' }, search: { worker: id } }),
    open,
    hide: () => set('showLoad', false),
    text: text.meter(home.name),
  }
}
