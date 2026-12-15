import { useQuery } from '@tanstack/react-query'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import {
  type AgentStatus,
  type HomeWorker,
  type HomeWorkers,
  refusedAs,
  type WorkerCapacity,
  workerName,
  type WorkerTask,
} from '@althar/contracts'
import type { BoardRunsOn } from '@althar/ui/board'
import type { LoadWorker, WorkerState } from '@althar/ui/chrome'
import type { ComputerWorker, WorkerRemovedView, WorkerSignInView } from '@althar/ui/setup'

import type { WorkerCheck, WorkerReachFound, WorkerSignInEvent, WorkerUninstall, WorkersHost } from '../../../homes/workers'

import { homeLacksCall, messageOf } from '../../data/client'
import { usePress } from '../../data/press'
import { keys } from '../../data/reads'
import { useServices } from '../../data/Services'
import { brandOf } from '../models/agents'
import { ago } from '../words/time'

/*
 * The home's workers (ADR-103), as Settings › Computers and the load
 * popover show them (`GetWorkers`): each worker it enrolled, whether it is
 * connected, how busy it is against its own number (Agents at once: an older
 * release takes one) and the tasks at work there, what it has free, the agents
 * it can run and the projects it may work on. Read every three seconds while
 * one of them shows and the window is in view, and never otherwise; each
 * shares the one reading. Removing one takes it off the list at once, before
 * the runtime says so, and keeps it off over every read until one no longer
 * lists it; it comes back only if it can't be removed.
 */

/** How often they are read again while they show. */
const EVERY = 3_000

export const text = {
  /** Why it takes no task yet: its sandbox, or each agent signed in there, none of which could start. */
  sandboxStops: 'Its agents’ sandbox can’t start',
  couldNotStart: (names: ReadonlyArray<string>) => `${new Intl.ListFormat(undefined).format(names)} couldn’t start`,
  /** Why it takes no task of a project yet: its git can't fetch the project's repository from its code host. */
  cantFetch: (repositories: ReadonlyArray<string>) =>
    repositories.length === 1 ? `Can’t fetch ${repositories[0]}` : `Can’t fetch ${repositories.length} repositories`,
  cores: (n: number) => (n === 1 ? '1 core' : `${n} cores`),
  platform: { linux: 'Linux', macos: 'macOS', windows: 'Windows' } as const,
}

/** Null while nothing shows them, before the first reading, or where the home can't say, as an older Althar can't. */
export const useWorkers = (shown: boolean): HomeWorkers | null => {
  const reading = useWorkersRead(shown)
  return shown ? (reading.data ?? null) : null
}

/** The read of the home's workers itself: what it gave, whether it failed, and reading again, where that matters. */
export const useWorkersRead = (shown: boolean) => {
  const { client } = useServices()
  return useQuery({
    queryKey: keys.workers,
    queryFn: () => client.getWorkers(),
    enabled: shown,
    refetchInterval: EVERY,
    refetchIntervalInBackground: false,
    staleTime: 0,
    retry: false,
  })
}

/** The tasks on a worker as far as they are known: being read, couldn't be read, or read. */
export type WorkerTasksRead =
  | { readonly state: 'reading' }
  | { readonly state: 'failed' }
  | { readonly state: 'read'; readonly tasks: ReadonlyArray<WorkerTask> }

/**
 * The tasks planned or placed on a worker, read while its sheet is open, for its Remove to name: none where no worker is
 * open, or from a home too old to say, whose removal moves none. `retry` reads them again.
 */
export const useWorkerTasks = (workerId: string | null): { readonly tasks: WorkerTasksRead | undefined; readonly retry: () => void } => {
  const { client } = useServices()
  const lacks = homeLacksCall(client, 'GetWorkerTasks')
  const read = useQuery({
    queryKey: keys.workerTasks(workerId ?? ''),
    queryFn: () => client.getWorkerTasks({ workerId: workerId ?? '' }),
    enabled: workerId !== null && !lacks,
    staleTime: 0,
    retry: false,
  })
  const { refetch } = read
  const retry = useCallback(() => void refetch(), [refetch])
  const tasks: WorkerTasksRead | undefined =
    workerId === null || lacks
      ? undefined
      : read.isFetching
        ? { state: 'reading' }
        : // A refresh that failed says so over what an earlier read found: tasks may have been put on it since.
          read.isError
          ? { state: 'failed' }
          : read.data !== undefined
            ? { state: 'read', tasks: read.data.tasks }
            : { state: 'reading' }
  return { tasks, retry }
}

/**
 * A worker taken out of the home, and what came of it taking itself off its computer: `asking` while that is found out
 * over SSH; `later` where this window can't ask, as one with no SSH address or a window on a paired device can't, and it
 * does so once it next reaches its home; else as found (`WorkerUninstall`).
 */
export interface RemovedWorker {
  readonly workerId: string
  readonly name: string
  readonly uninstall: { readonly kind: 'asking' } | { readonly kind: 'later' } | WorkerUninstall
}

export interface RemoveWorkerModel {
  /** Takes it out, its tasks moving home first; `stopWork`, its tasks' leads at work there stopped first. */
  readonly remove: (worker: HomeWorker, stopWork: boolean) => void
  /** The workers kept off the list: each being removed, or removed and still listed by the reads. */
  readonly hidden: ReadonlySet<string>
  /** Lets go of each removed worker a read no longer lists. */
  readonly confirmed: (workers: ReadonlyArray<HomeWorker>) => void
  /** The last worker couldn't be removed: what the runtime said. */
  readonly failed: string | null
  /** The worker whose removal was refused as its tasks' leads are at work there: its Remove offers to stop that work. */
  readonly working: string | null
  /** The workers taken out since this opened, and what came of their uninstalls, until each is put away. */
  readonly removed: ReadonlyArray<RemovedWorker>
  readonly dismiss: (workerId: string) => void
}

/**
 * Takes a worker out of the home: off the list at once, held off it over every read while the runtime brings its tasks
 * home, which takes a while, and once it is out until a read no longer lists it; back on it with why where the runtime
 * refuses. Once it is out, what came of it taking itself off its computer is found out over SSH (`uninstall`), where
 * this window may reach it.
 */
export const useRemoveWorker = (host?: Pick<WorkersHost, 'uninstall'>): RemoveWorkerModel => {
  const { client, cache } = useServices()
  const press = usePress()
  const [failed, setFailed] = useState<string | null>(null)
  const [refusedAtWork, setRefusedAtWork] = useState<string | null>(null)
  const [removed, setRemoved] = useState<ReadonlyArray<RemovedWorker>>([])
  // Each worker kept off the list, by its id: `removing` until the runtime answers, `removed` until a read agrees.
  const [gone, setGone] = useState<ReadonlyMap<string, 'removing' | 'removed'>>(new Map())
  const goneAs = useCallback(
    (workerId: string, as: 'removing' | 'removed' | null) =>
      setGone((was) => {
        const next = new Map(was)
        if (as === null) next.delete(workerId)
        else next.set(workerId, as)
        return next
      }),
    [],
  )
  const found = useCallback(
    (workerId: string, result: RemovedWorker['uninstall']) =>
      setRemoved((was) => was.map((one) => (one.workerId === workerId ? { ...one, uninstall: result } : one))),
    [],
  )
  const remove = useCallback(
    (worker: HomeWorker, stopWork: boolean) => {
      const { workerId } = worker
      // Only one its home set up takes itself off its computer; asked over SSH where this window may reach it. Its home
      // keeps the SSH address it set it up at, connected or not; what it runs, only as it connects.
      const managed = worker.anyProject === true || worker.ssh !== undefined
      const ssh = host === undefined || !managed ? undefined : worker.ssh
      void press({
        show: () => {
          goneAs(workerId, 'removing')
          setFailed(null)
          setRefusedAtWork(null)
          if (managed)
            setRemoved((was) => [
              ...was.filter((one) => one.workerId !== workerId),
              { workerId, name: workerName(worker), uninstall: { kind: ssh === undefined ? 'later' : 'asking' } },
            ])
        },
        send: () => client.removeWorker({ workerId, ...(stopWork ? { stopWork: true } : {}) }),
        kept: () => {
          goneAs(workerId, 'removed')
          void cache.refetchQueries({ queryKey: keys.workers })
          if (ssh === undefined || host === undefined) return
          host.uninstall(ssh, workerId).then(
            (result) => found(workerId, result),
            () => found(workerId, { kind: 'unknown' }),
          )
        },
        back: (error) => {
          goneAs(workerId, null)
          void cache.refetchQueries({ queryKey: keys.workers })
          setRemoved((was) => was.filter((one) => one.workerId !== workerId))
          if (refusedAs(error, 'WorkerRemoveRefused', 'working')) setRefusedAtWork(workerId)
          setFailed(messageOf(error))
        },
      })
    },
    [cache, client, found, goneAs, host, press],
  )
  const dismiss = useCallback((workerId: string) => setRemoved((was) => was.filter((one) => one.workerId !== workerId)), [])
  const confirmed = useCallback(
    (workers: ReadonlyArray<HomeWorker>) =>
      setGone((was) => {
        const still = [...was].filter(([workerId, as]) => as === 'removing' || workers.some((one) => one.workerId === workerId))
        return still.length === was.size ? was : new Map(still)
      }),
    [],
  )
  const hidden = useMemo(() => new Set(gone.keys()), [gone])
  return { remove, hidden, confirmed, failed, working: refusedAtWork, removed, dismiss }
}

/** A removed worker's strip, as Computers shows it, from what came of its uninstall. */
export const removedViewOf = ({ workerId, name, uninstall }: RemovedWorker): WorkerRemovedView => {
  const at = { id: workerId, name }
  switch (uninstall.kind) {
    case 'asking':
    case 'later':
    case 'elsewhere':
    case 'off':
    case 'unknown':
      return { ...at, state: uninstall.kind }
    case 'done':
      return {
        ...at,
        state: uninstall.stays.length === 0 ? 'gone' : 'stays',
        ...(uninstall.stays.length === 0 ? {} : { stays: uninstall.stays }),
        ...(uninstall.rule ? { rule: true } : {}),
      }
  }
}

/**
 * The worker a task runs on, as its board card's tag names it (ADR-103), and whether it is offline: the one its plan
 * places it on (its card's `workerId`), named and judged from the home's workers. None on the home, before the first
 * reading, or from an older home that doesn't say where a task runs. Not from which worker holds it: one gone offline
 * holds a task until it says it stopped, long after the task has moved home.
 */
export const runsOnOf = (workers: HomeWorkers | null, workerId: string | undefined): BoardRunsOn | null => {
  if (workerId === undefined) return null
  const worker = workers?.workers.find((one) => one.workerId === workerId)
  if (worker === undefined) return null
  return worker.connected ? { name: workerName(worker) } : { name: workerName(worker), offline: true }
}

/** The home's tasks at work on a worker: all of them, or from an older home, the one it says. */
export const tasksOf = (worker: HomeWorker) => worker.tasks ?? (worker.task === null ? [] : [worker.task])

/** How many tasks a worker runs at once: its number, or one for an older release. */
export const atOnceOf = (worker: HomeWorker) => worker.atOnce?.count ?? 1

/**
 * Where a worker stands: offline; at work, on as many tasks as its number lets; out of memory or disk; not ready, where
 * its check found its sandbox can't start or none of the agents signed in there could; or free.
 */
export const workerStateOf = (worker: HomeWorker): WorkerState =>
  !worker.connected
    ? 'offline'
    : worker.busy || tasksOf(worker).length > 0
      ? 'working'
      : worker.capacity?.freeMemoryMib === 0 || worker.capacity?.freeDiskMib === 0
        ? 'full'
        : unreadyOf(worker) !== undefined || failedStartsOf(worker) !== undefined || cantFetchOf(worker).length > 0
          ? 'unready'
          : 'free'

/**
 * The repositories of a worker's projects its check found it can't fetch from their code host with its own sign-in: a task
 * of that project there finds none of its code. None where it fetches each, or hasn't said, as an older worker doesn't.
 */
export const cantFetchOf = (worker: Pick<HomeWorker, 'access'>) =>
  (worker.access ?? []).flatMap((access) =>
    access.fetches
      ? []
      : [
          {
            repository: access.repository,
            problem: access.problem ?? '',
            ...(access.host === undefined ? {} : { host: access.host }),
            ...(access.signIn === undefined ? {} : { signIn: access.signIn }),
          },
        ],
  )

/**
 * The agents signed in on a worker, each its check couldn't start, with why where it said: a task placed there finds no
 * agent to run it. None where any of them starts, none is signed in, or its check hasn't said of one yet. Where the home
 * doesn't say who is signed in there, as for a worker it didn't set up, each its check started.
 */
export const failedStartsOf = (
  worker: Pick<HomeWorker, 'readiness' | 'signedIn' | 'providers'>,
): ReadonlyArray<{ readonly providerId: string; readonly problem?: string }> | undefined => {
  const started = worker.readiness?.agents
  if (started === undefined) return undefined
  const signedIn =
    worker.signedIn === undefined ? started.map((agent) => agent.providerId) : worker.signedIn.filter((id) => worker.providers.includes(id))
  const failed = signedIn.flatMap((id) => {
    const checked = started.find((agent) => agent.providerId === id)
    return checked === undefined || checked.starts
      ? []
      : [{ providerId: id, ...(checked.problem === undefined ? {} : { problem: checked.problem }) }]
  })
  return failed.length === 0 || failed.length < signedIn.length ? undefined : failed
}

const GIB = 1024

/** What a worker has free, from the MiB it reports, as the load meter says memory: 12.4 GB, 640 MB. */
export const mibOf = (mib: number): string => (mib >= GIB ? `${Number((mib / GIB).toFixed(1))} GB` : `${mib} MB`)

/** What a worker is, in a line: Linux · arm64 · 16 cores. */
export const workerKindOf = (capacity: WorkerCapacity): string =>
  `${text.platform[capacity.platform]} · ${capacity.architecture} · ${text.cores(capacity.cpuCores)}`

/** A worker as Settings › Computers has it; `agentName` names an agent by its id, as this home has it. */
export const computerWorkerOf = (
  worker: HomeWorker,
  agentName: (id: string) => string,
  reachable = false,
  homeAgents: ReadonlyArray<Pick<AgentStatus, 'id' | 'installed' | 'accounts'>> = [],
): ComputerWorker => {
  const { capacity, signedIn, atOnce } = worker
  const installed = homeAgents.filter((agent) => agent.installed)
  const unsupported =
    worker.connected && worker.anyProject === true ? installed.filter((agent) => !worker.providers.includes(agent.id)) : []
  const agents = [...worker.providers, ...unsupported.map((agent) => agent.id)]
  return {
    id: worker.workerId,
    name: workerName(worker),
    kind: capacity === undefined ? null : workerKindOf(capacity),
    state: workerStateOf(worker),
    tasks: tasksOf(worker).map((task) => ({ id: task.threadId, title: task.title, project: task.project })),
    ...(atOnce === undefined ? {} : { atOnce: { count: atOnce.count, own: atOnce.own !== null, machine: atOnce.machine } }),
    ...(worker.connected && worker.inUse === true ? { inUse: true } : {}),
    memoryFree: capacity === undefined ? null : mibOf(capacity.freeMemoryMib),
    diskFree: capacity === undefined ? null : mibOf(capacity.freeDiskMib),
    agents: agents.map((id) => {
      const mark = brandOf(id)
      const checked = worker.readiness?.agents?.find((agent) => agent.providerId === id)
      const providerNames =
        signedIn?.includes(id) === false
          ? [
              ...new Set(
                installed
                  .find((agent) => agent.id === id)
                  ?.accounts.flatMap((account) => account.providers?.map((provider) => provider.name) ?? []),
              ),
            ]
          : []
      return {
        id,
        name: agentName(id),
        ...(mark === undefined ? {} : { mark }),
        ...(signedIn === undefined ? {} : { signedIn: signedIn.includes(id) }),
        // Whether its check started it, and where not, why in its own words.
        ...(checked === undefined
          ? {}
          : { started: checked.starts, ...(checked.starts || checked.problem === undefined ? {} : { problem: checked.problem }) }),
        ...(unsupported.some((agent) => agent.id === id) ? { unsupported: true } : {}),
        ...(providerNames.length === 0 ? {} : { providerNames }),
      }
    }),
    projects: worker.projects.map(({ name }) => name),
    projectIds: worker.projects.map(({ id }) => id),
    managed: worker.anyProject === true,
    // Its agents sign in over the SSH address it was set up at, from a window that can reach it.
    reachable: reachable && worker.ssh !== undefined,
    // Offline, yet holding a task's workspace: it went offline during that task, and keeps it until it says it stopped.
    stranded: !worker.connected && worker.busy,
    ...(unreadyOf(worker) === undefined ? {} : { unready: unreadyOf(worker) }),
    ...(cantFetchOf(worker).length === 0 ? {} : { cantFetch: cantFetchOf(worker) }),
  }
}

/**
 * What a worker's own check found that stops a task there (ADR-103), in words, with the command its administrator runs:
 * its agents' sandbox, which Runs on greys it out for. None where it starts, or the worker hasn't checked.
 */
export const unreadyOf = (worker: Pick<HomeWorker, 'readiness'>): ComputerWorker['unready'] => {
  const sandbox = worker.readiness?.sandbox
  if (sandbox === undefined || sandbox.starts) return undefined
  if (sandbox.problem === 'NoUserNamespaces')
    return sandbox.fix === undefined
      ? {
          title: 'Its agents’ sandbox can’t start.',
          body: 'This Linux keeps user namespaces off, which it needs. Have its administrator turn them on.',
        }
      : {
          title: 'Its agents’ sandbox can’t start.',
          body: 'This Linux lets only programs it names make the namespaces it needs. Have its administrator run this once there:',
          command: sandbox.fix,
        }
  if (sandbox.problem === 'NoBubblewrap' || sandbox.problem === 'NoSocat')
    return {
      title: 'Its agents’ sandbox can’t start.',
      body: 'Its release lacks what the sandbox needs: add it again to install it afresh.',
    }
  return { title: 'Its agents’ sandbox can’t start.', body: 'Its check found bubblewrap couldn’t make a sandbox there.' }
}

/**
 * A worker in the load popover, on one line: where it stands from its live activity, its agents at work of its number,
 * the CPU and memory it reports, offline since when, and not ready with why. Never as one task: it runs as many as its
 * number. `agentName` names an agent by its id, as this home has it.
 */
export const loadWorkerOf = (worker: HomeWorker, agentName: (id: string) => string = (id) => id, now: Date = new Date()): LoadWorker => {
  const { activity, capacity, atOnce } = worker
  // Readiness is its own: a task's folder kept there reads working to an older home's standing, but not here.
  const working = activity === 'working' || (activity !== 'idle' && workerStateOf(worker) === 'working')
  const state = !worker.connected
    ? 'offline'
    : activity === 'updating' || worker.update?.state === 'started'
      ? 'updating'
      : working
        ? 'working'
        : capacity?.freeMemoryMib === 0 || capacity?.freeDiskMib === 0
          ? 'full'
          : unreadyOf(worker) !== undefined || failedStartsOf(worker) !== undefined || cantFetchOf(worker).length > 0
            ? 'unready'
            : 'free'
  const away = state === 'offline' && worker.seen?.leftAt !== undefined ? ago(worker.seen.leftAt, now) : ''
  const why =
    state !== 'unready'
      ? ''
      : unreadyOf(worker) !== undefined
        ? text.sandboxStops
        : failedStartsOf(worker) !== undefined
          ? text.couldNotStart((failedStartsOf(worker) ?? []).map(({ providerId }) => agentName(providerId)))
          : text.cantFetch(cantFetchOf(worker).map(({ repository }) => repository))
  return {
    id: worker.workerId,
    name: workerName(worker),
    state,
    ...(atOnce === undefined || state === 'updating' || state === 'offline'
      ? {}
      : { agents: { running: tasksOf(worker).length, atOnce: atOnce.count } }),
    ...(capacity?.cpuPercent === undefined ? {} : { cpu: capacity.cpuPercent / 100 }),
    ...(capacity?.totalMemoryMib === undefined ? {} : { memory: Math.max(0, 1 - capacity.freeMemoryMib / capacity.totalMemoryMib) }),
    ...(away === '' ? {} : { away }),
    ...(why === '' ? {} : { why }),
    // Asked or waiting on its tasks, an update holds it from new work, whatever else it is: Free would say otherwise.
    ...(state !== 'offline' && state !== 'updating' && (worker.update?.state === 'asked' || worker.update?.state === 'waiting')
      ? { updateNext: true as const }
      : {}),
  }
}

export interface WorkerProjectsModel {
  /** Picks the projects a worker works on: shown at once, taken back with a line where the home refuses. */
  readonly set: (workerId: string, projects: ReadonlyArray<{ readonly id: string; readonly name: string }>) => void
  readonly failed: string | null
}

export const useWorkerProjects = (): WorkerProjectsModel => {
  const { client, cache } = useServices()
  const [failed, setFailed] = useState<string | null>(null)
  const set = useCallback(
    (workerId: string, projects: ReadonlyArray<{ readonly id: string; readonly name: string }>) => {
      setFailed(null)
      void cache.cancelQueries({ queryKey: keys.workers })
      cache.setQueryData<HomeWorkers>(keys.workers, (was) =>
        was === undefined
          ? was
          : { ...was, workers: was.workers.map((one) => (one.workerId === workerId ? { ...one, projects: [...projects] } : one)) },
      )
      client.setWorkerProjects({ workerId, projectIds: projects.map(({ id }) => id) }).catch((error: unknown) => {
        void cache.refetchQueries({ queryKey: keys.workers })
        setFailed(error instanceof Error ? error.message : 'Couldn’t change its projects.')
      })
    },
    [cache, client],
  )
  return { set, failed }
}

export interface WorkerAtOnceModel {
  /** Sets how many tasks a worker runs at once, shown at once; null goes back to its default. */
  readonly set: (workerId: string, count: number | null) => void
  /** The workers as read, each choice still on its way shown over what the read says. */
  readonly shown: HomeWorkers | null
  /** Each worker's latest change that couldn't be kept, by its id, with why. */
  readonly failed: ReadonlyMap<string, string>
}

/** A worker with this number of its own (null: its default) shown. */
const withAtOnce = (worker: HomeWorker, count: number | null): HomeWorker =>
  worker.atOnce === undefined
    ? worker
    : { ...worker, atOnce: { ...worker.atOnce, own: count, count: count ?? worker.atOnce.machine.count } }

/**
 * A worker's Agents at once, as Settings › Computers changes it: shown at once, over every read until the runtime has
 * kept it, and then until a read made after that lands, which says what the home has from then on, whether that is the
 * choice or a later one made elsewhere. A read from before, one of an earlier change, or one that fails moves nothing
 * back; the next read that lands settles it. Each worker's apart: where its latest change can't be kept, it goes back to
 * what the runtime has, read again, with a line for that worker; a change to another worker meanwhile hides nothing.
 */
export const useWorkerAtOnce = (workers: HomeWorkers | null): WorkerAtOnceModel => {
  const { client, cache } = useServices()
  // How many reads of the workers have come back from the home, by this window: never a change written into what was read
  // (`setQueryData`), as picking a worker's projects writes, which says nothing of what the home has.
  const [reads, setReads] = useState(0)
  const readsNow = useRef(0)
  useEffect(() => {
    const workersKey = JSON.stringify(keys.workers)
    return cache.getQueryCache().subscribe((event) => {
      if (event.type !== 'updated' || event.action.type !== 'success' || event.action.manual === true) return
      if (JSON.stringify(event.query.queryKey) !== workersKey) return
      readsNow.current += 1
      setReads(readsNow.current)
    })
  }, [cache])
  // The choices on their way, by worker: the number, which change it was, so only the latest counts, and once the runtime
  // kept it, how many reads had come back by then (`keptAfter`): one coming back after those was made after it was kept.
  const [pending, setPending] = useState<
    ReadonlyMap<string, { readonly count: number | null; readonly at: number; readonly keptAfter?: number }>
  >(new Map())
  const [failed, setFailed] = useState<ReadonlyMap<string, string>>(new Map())
  const made = useRef(0)
  const latest = useRef(new Map<string, number>())
  const set = useCallback(
    (workerId: string, count: number | null) => {
      const at = ++made.current
      latest.current.set(workerId, at)
      setPending((was) => new Map(was).set(workerId, { count, at }))
      setFailed((was) => {
        if (!was.has(workerId)) return was
        const next = new Map(was)
        next.delete(workerId)
        return next
      })
      client.setWorkerAgentsAtOnce({ workerId, count }).then(
        // Kept: read afresh. Reads on their way are called off as it starts, so any that lands from now on was made after
        // it was kept, and settles it.
        () => {
          if (latest.current.get(workerId) !== at) return
          const keptAfter = readsNow.current
          setPending((was) => {
            const one = was.get(workerId)
            return one?.at === at ? new Map(was).set(workerId, { ...one, keptAfter }) : was
          })
          void cache.refetchQueries({ queryKey: keys.workers })
        },
        (error: unknown) => {
          // Only this worker's latest change goes back.
          if (latest.current.get(workerId) !== at) return
          setPending((was) => {
            if (was.get(workerId)?.at !== at) return was
            const next = new Map(was)
            next.delete(workerId)
            return next
          })
          setFailed((was) =>
            new Map(was).set(workerId, error instanceof Error ? error.message : 'Couldn’t change how many it runs at once.'),
          )
          void cache.refetchQueries({ queryKey: keys.workers })
        },
      )
    },
    [cache, client],
  )
  // A read coming back after a choice was kept says what the home has: the choice, or a later one made elsewhere.
  useEffect(() => {
    const settled = [...pending].filter(([, one]) => one.keptAfter !== undefined && reads > one.keptAfter)
    if (settled.length === 0) return
    setPending((was) => {
      const next = new Map(was)
      for (const [workerId, { at }] of settled) if (next.get(workerId)?.at === at) next.delete(workerId)
      return next
    })
  }, [pending, reads, workers])
  const shown = useMemo(
    () =>
      workers === null || pending.size === 0
        ? workers
        : {
            ...workers,
            workers: workers.workers.map((one) => {
              const chosen = pending.get(one.workerId)
              return chosen === undefined ? one : withAtOnce(one, chosen.count)
            }),
          },
    [pending, workers],
  )
  return { set, shown, failed }
}

/**
 * A worker's check run from here, by Check again: under way, what it found of its sandbox, or of each agent signed in
 * there, or that it couldn't run.
 */
export type WorkerCheckView =
  | { readonly kind: 'checking' }
  | { readonly kind: 'checked'; readonly sandbox: NonNullable<HomeWorker['readiness']>['sandbox'] }
  | { readonly kind: 'agents'; readonly agents: WorkerCheck['agents'] }
  | { readonly kind: 'failed' }
  /** Its release ran its check without saying what it found: an older one. */
  | { readonly kind: 'unsaid' }

export const checkText = {
  stillFails: 'Checked again: it still can’t start.',
  failed: (name: string) => `Couldn’t check ${name} over SSH. Althar’s log says why.`,
  unsaid: (name: string) => `${name}’s release doesn’t say what its check found. Update it, then check again.`,
}

export interface WorkerCheckModel {
  /** Each worker checked from here, by its id: held over the home's reads until one says what it found. */
  readonly checks: ReadonlyMap<string, WorkerCheckView>
  readonly check: (worker: HomeWorker) => void
  /** Lets go of each check a read of the home now says too. */
  readonly confirmed: (workers: ReadonlyArray<HomeWorker>) => void
}

/**
 * Check again on a worker's sandbox problem, or on an agent signed in there that couldn't start: the worker's whole check,
 * run now over the SSH address it was set up at, as after a sign-in. What it found shows at once, over the home's reads,
 * until the worker's next heartbeats tell its home the same: a sandbox an administrator let start, or an agent put right
 * there, clears within seconds of the press, not at the worker's next check of its own.
 */
export const useWorkerCheck = (): WorkerCheckModel => {
  const { host } = useServices()
  const bridge = host.workers
  const [checks, setChecks] = useState<ReadonlyMap<string, WorkerCheckView>>(new Map())
  const check = useCallback(
    (worker: HomeWorker) => {
      const ssh = worker.ssh
      if (bridge === undefined || ssh === undefined) return
      const id = worker.workerId
      const settle = (view: WorkerCheckView) =>
        setChecks((before) => (before.get(id)?.kind === 'checking' ? new Map(before).set(id, view) : before))
      setChecks((before) => new Map(before).set(id, { kind: 'checking' }))
      // Its sandbox, said as soon as the check sees it, where the home says it fails; else its agents, each started once.
      if (worker.readiness?.sandbox.starts !== false) {
        bridge.agents(ssh).then(
          // A release that doesn't say its check says no agent: the home's reads stand, with why nothing changed.
          (agents) => settle(agents.length === 0 ? { kind: 'unsaid' } : { kind: 'agents', agents }),
          () => settle({ kind: 'failed' }),
        )
        return
      }
      bridge.check(ssh).then(
        (found) =>
          // A release that doesn't say its check: the home's reads stand, with why nothing changed.
          settle(
            found === null
              ? { kind: 'unsaid' }
              : {
                  kind: 'checked',
                  sandbox: found.starts
                    ? { starts: true }
                    : { starts: false, problem: found.problem, ...(found.fix === undefined ? {} : { fix: found.fix }) },
                },
          ),
        () => settle({ kind: 'failed' }),
      )
    },
    [bridge],
  )
  // A sandbox or an agent that starts now is let go once the home says so too; one that still fails keeps its line until the
  // next press, or until the home says it starts after all.
  const confirmed = useCallback(
    (workers: ReadonlyArray<HomeWorker>) =>
      setChecks((before) => {
        const still = [...before].filter(([id, view]) => {
          const worker = workers.find((one) => one.workerId === id)
          const readiness = worker?.readiness
          if (worker === undefined || readiness === undefined || view.kind === 'checking') return true
          if (view.kind === 'checked') return !readiness.sandbox.starts
          const starts = (agent: string) => readiness.agents?.find((one) => one.providerId === agent)?.starts === true
          // Each agent as the check found it: started or not, and signed in or not, where the home says who is.
          if (view.kind === 'agents')
            return view.agents.some(
              (agent) =>
                (agent.started !== undefined && !starts(agent.id)) ||
                (worker.signedIn !== undefined && worker.signedIn.includes(agent.id) !== agent.signedIn),
            )
          return !readiness.sandbox.starts || (worker.signedIn ?? []).some((agent) => !starts(agent))
        })
        return still.length === before.size ? before : new Map(still)
      }),
    [],
  )
  return { checks, check, confirmed }
}

/**
 * A worker as Check again found it, over the home's read: its sandbox, as the check said; or each agent it started, and
 * who it found signed in there.
 */
export const checkedWorker = (worker: HomeWorker, view: WorkerCheckView | undefined): HomeWorker => {
  if (worker.readiness === undefined) return worker
  if (view?.kind === 'checked') return { ...worker, readiness: { ...worker.readiness, sandbox: view.sandbox } }
  if (view?.kind !== 'agents') return worker
  const started = view.agents.flatMap(({ id, started, message }) =>
    started === undefined ? [] : [{ providerId: id, starts: started, ...(started || message === undefined ? {} : { problem: message }) }],
  )
  const signedIn = worker.signedIn?.filter((id) => !view.agents.some((agent) => agent.id === id && !agent.signedIn))
  return {
    ...worker,
    readiness: {
      ...worker.readiness,
      agents: [
        ...(worker.readiness.agents ?? []).filter((agent) => !started.some((one) => one.providerId === agent.providerId)),
        ...started,
      ],
    },
    ...(signedIn === undefined
      ? {}
      : {
          signedIn: [
            ...signedIn,
            ...view.agents.filter((agent) => agent.signedIn && !signedIn.includes(agent.id)).map((agent) => agent.id),
          ],
        }),
  }
}

/** Its problem, with Check again's press as it stands: under way, or what it found where that is no change. */
export const checkedUnready = (
  unready: ComputerWorker['unready'],
  view: WorkerCheckView | undefined,
  name: string,
): ComputerWorker['unready'] =>
  unready === undefined || view === undefined
    ? unready
    : view.kind === 'checking'
      ? { ...unready, checking: true }
      : {
          ...unready,
          note: view.kind === 'failed' ? checkText.failed(name) : view.kind === 'unsaid' ? checkText.unsaid(name) : checkText.stillFails,
        }

/**
 * Its agents, each signed in that couldn't start with Check again's press as it stands: under way, or what it found where
 * that is no change.
 */
export const checkedAgents = (
  agents: ComputerWorker['agents'],
  view: WorkerCheckView | undefined,
  name: string,
): ComputerWorker['agents'] =>
  view === undefined || view.kind === 'checked'
    ? agents
    : agents.map((agent) =>
        agent.signedIn !== true || agent.started !== false
          ? agent
          : view.kind === 'checking'
            ? { ...agent, checking: true }
            : {
                ...agent,
                note:
                  view.kind === 'failed' ? checkText.failed(name) : view.kind === 'unsaid' ? checkText.unsaid(name) : checkText.stillFails,
              },
      )

/** A worker asked over SSH whether it reaches its home: what it found, when, and whether it is being asked now. */
export interface WorkerReachAsked {
  readonly found?: WorkerReachFound | undefined
  /** When it last answered, ISO 8601. */
  readonly at?: string | undefined
  readonly checking: boolean
}

export interface WorkerReachModel {
  /** Each worker asked from here, by its id, while it isn't connected. */
  readonly asked: ReadonlyMap<string, WorkerReachAsked>
  /**
   * Asks it now, over the SSH address it was set up at, giving it `addresses`, where its home asks workers to reach it
   * now; what it found before stays shown meanwhile.
   */
  readonly ask: (worker: HomeWorker, addresses?: ReadonlyArray<string>) => void
  /** Lets go of each that has connected since: what it found is of no use then. */
  readonly confirmed: (workers: ReadonlyArray<HomeWorker>) => void
}

/**
 * Whether a worker that isn't connected reaches its home, by its own `reach` over SSH (main's `workerSetups`): a worker
 * calls its home, never the other way round, so only it can say which of the home's addresses it reaches. Shown at once
 * as being asked, with what it found before, and what it finds as it says.
 */
export const useWorkerReach = (): WorkerReachModel => {
  const { host } = useServices()
  const bridge = host.workers
  const [asked, setAsked] = useState<ReadonlyMap<string, WorkerReachAsked>>(new Map())
  const ask = useCallback(
    (worker: HomeWorker, addresses?: ReadonlyArray<string>) => {
      const ssh = worker.ssh
      if (bridge === undefined || ssh === undefined) return
      const id = worker.workerId
      setAsked((before) => new Map(before).set(id, { ...before.get(id), checking: true }))
      const settle = (found: WorkerReachFound | undefined) =>
        setAsked((before) =>
          before.has(id)
            ? new Map(before).set(id, {
                ...(found === undefined ? { found: before.get(id)?.found } : { found }),
                at: new Date().toISOString(),
                checking: false,
              })
            : before,
        )
      bridge.reach(ssh, worker.workerId, addresses).then(settle, () => settle({ kind: 'off' }))
    },
    [bridge],
  )
  const confirmed = useCallback(
    (workers: ReadonlyArray<HomeWorker>) =>
      setAsked((before) => {
        const still = [...before].filter(([id]) => !workers.some((one) => one.workerId === id && one.connected))
        return still.length === before.size ? before : new Map(still)
      }),
    [],
  )
  return { asked, ask, confirmed }
}

export interface WorkerSignInModel {
  readonly signingIn: WorkerSignInView | null
  /** Who is signed in on a worker, as a sign-in that ended here showed it, until a read of the home says so too. */
  readonly held: ReadonlyMap<string, ReadonlyArray<string>>
  readonly confirmed: (workers: ReadonlyArray<HomeWorker>) => void
  readonly start: (worker: HomeWorker, agent: string) => void
  readonly paste: (code: string) => void
  /** Reads who is signed in on the worker again, for a sign-in run in a terminal there. */
  readonly check: () => void
  readonly cancel: () => void
}

/**
 * An agent's sign-in on a worker, over the SSH address it was set up at (main's `workerSetups`): its steps as the
 * agent's own sign-in says them; once over, the worker says again who is signed in, and the list is read again.
 */
export const useWorkerSignIn = (): WorkerSignInModel => {
  const { host } = useServices()
  const bridge = host.workers
  const [signingIn, setSigningIn] = useState<WorkerSignInView | null>(null)
  // The worker a sign-in is under way on, by its SSH address, for Check; and the sign-in as it stands, for its answer.
  const address = useRef<string | undefined>(undefined)
  const signingInRef = useRef<WorkerSignInView | null>(null)
  signingInRef.current = signingIn
  const [held, setHeld] = useState<ReadonlyMap<string, ReadonlyArray<string>>>(new Map())
  useEffect(
    () =>
      bridge?.onSignIn((event: WorkerSignInEvent) =>
        setSigningIn((was) => {
          if (was === null) return was
          switch (event.kind) {
            case 'getting':
              return {
                ...was,
                step: {
                  kind: 'getting',
                  percent:
                    event.totalBytes !== undefined && event.totalBytes > 0
                      ? Math.min(100, Math.floor((event.bytes / event.totalBytes) * 100))
                      : 0,
                },
              }
            case 'terminal':
              return { ...was, step: { kind: 'terminal', command: event.command } }
            case 'device':
              return { ...was, step: { kind: 'code', code: event.code, page: event.page } }
            case 'browser':
              return { ...was, step: { kind: 'browser', link: event.link, paste: event.paste } }
            case 'refused':
              return was.step.kind === 'browser' ? { ...was, step: { ...was.step, refused: event.message } } : was
            case 'failed':
              return { ...was, step: { kind: 'failed', message: event.message } }
            case 'agents': {
              // Signed in there: shown at once, and held until a read of the home says so too (its worker says it with its
              // next heartbeats), so an older read never takes it back.
              const signedIn = event.agents.filter((agent) => agent.signedIn).map((agent) => agent.id)
              setHeld((before) => new Map(before).set(was.workerId, signedIn))
              // A sign-in run in a terminal stays, its line and Check, until it is done there.
              return was.step.kind === 'terminal' && !signedIn.includes(was.agent) ? was : null
            }
            default:
              return was
          }
        }),
      ),
    [bridge],
  )
  // Let go of each a read now says as it was shown.
  const confirmed = useCallback(
    (workers: ReadonlyArray<HomeWorker>) =>
      setHeld((before) => {
        const same = (one: ReadonlyArray<string>, other: ReadonlyArray<string>) =>
          one.length === other.length && one.every((id) => other.includes(id))
        const still = [...before].filter(
          ([workerId, signedIn]) => !workers.some((worker) => worker.workerId === workerId && same(worker.signedIn ?? [], signedIn)),
        )
        return still.length === before.size ? before : new Map(still)
      }),
    [],
  )
  return {
    signingIn,
    held,
    confirmed,
    start: (worker, agent) => {
      if (bridge === undefined || worker.ssh === undefined) return
      address.current = worker.ssh
      setSigningIn({ workerId: worker.workerId, agent, step: { kind: 'starting' } })
      // Codex signs in with a one-time code on another device; Claude Code's page shows a code to paste back.
      bridge.signIn(worker.ssh, agent, agent === 'codex' ? 'device' : 'browser').catch((error: unknown) =>
        setSigningIn({
          workerId: worker.workerId,
          agent,
          step: { kind: 'failed', message: error instanceof Error ? error.message : 'The sign-in couldn’t start.' },
        }),
      )
    },
    paste: (code) => {
      void bridge?.signInAct({ paste: code })
    },
    check: () => {
      const ssh = address.current
      const at = signingInRef.current
      if (bridge === undefined || ssh === undefined || at === null) return
      setSigningIn((was) => (was?.step.kind === 'terminal' ? { ...was, step: { ...was.step, checking: true, notYet: false } } : was))
      // Its answer, for the sign-in it was asked for, as long as that is still the one under way.
      const settle = (signedIn: boolean | undefined, ids: ReadonlyArray<string>) => {
        if (signedIn === true) setHeld((before) => new Map(before).set(at.workerId, ids))
        setSigningIn((was) =>
          was === null || was.workerId !== at.workerId || was.agent !== at.agent || was.step.kind !== 'terminal'
            ? was
            : signedIn === true
              ? null
              : { ...was, step: { ...was.step, checking: false, notYet: signedIn === false } },
        )
      }
      bridge.agents(ssh).then(
        (agents) => {
          const ids = agents.filter((one) => one.signedIn).map((one) => one.id)
          settle(ids.includes(at.agent), ids)
        },
        () => settle(undefined, []),
      )
    },
    cancel: () => {
      setSigningIn(null)
      void bridge?.signInAct({ cancel: true })
    },
  }
}
