import { lstat } from 'node:fs/promises'
import { join } from 'node:path'

import { fileErrorCode } from '@althar/runtime/privateFiles'
import type { WorkerExecutionPlatform } from '@althar/runtime'
import type { listenWorkers, WorkerWorkspacePaths, WorkerListener } from '@althar/runtime/workerWorkspace'
import { AgentRequestFailed, AgentStartFailed } from '@althar/provider-adapters'
import { Effect, Scope } from 'effect'
import { said } from '../startup/language'

/*
 * This Mac's workspace and its workers (ADR-103). A profile that keeps a worker configuration listens for them from the
 * start; one that doesn't yet opens its worker port the first time the person adds a worker, as its own authority,
 * without a restart. The worker transport is loaded only then: a profile with no workers never loads it.
 */

type Workspace = typeof import('@althar/runtime/workerWorkspace')

/**
 * What the runtime asks of its workers, each member passed on to the transport once that is loaded: all of them, so one
 * added to the platform and forgotten here doesn't compile. `kept` goes to the listener.
 */
type Delegating = Pick<WorkerExecutionPlatform, 'kept'> & Required<Omit<WorkerExecutionPlatform, 'kept'>>

/** What the runtime gives its workers once, as it starts: whom they ask, or tell, of a task's folder there. */
type Given = 'fetchesFrom' | 'ownedOn' | 'openingOn' | 'setAsideOn' | 'tornOn'

export const workersForProfile = (
  paths: WorkerWorkspacePaths,
  connectionChanged?: Parameters<typeof listenWorkers>[2],
  /** A port it opened after the runtime was ready, for main's list of the runtime's own ports. */
  opened?: (port: number) => void,
) =>
  Effect.gen(function* () {
    const exists = yield* Effect.tryPromise({
      try: async () => {
        try {
          await lstat(join(paths.profile, 'workers.json'))
          return true
        } catch (error) {
          if (fileErrorCode(error) === 'ENOENT') return false
          throw error
        }
      },
      catch: () => 'Could not read the worker configuration directory.',
    }).pipe(Effect.catch((message) => Effect.as(Effect.logWarning(message), false)))
    // Made before the runtime, so it closes after it: a session that stops as the runtime does stops its agent on a worker, and
    // hears that it has, over the workers' own connections.
    const scope = yield* Scope.fork(yield* Effect.scope, 'sequential')
    let workspace: Workspace | undefined
    let execution: WorkerExecutionPlatform | undefined
    // The workspace's names at Althar's relay, as the runtime gave them last, for a worker transport that loads after.
    let atRelay: ReadonlyArray<string> = []
    let listener: WorkerListener | undefined
    let workspaceId: string | undefined
    const load = Effect.tryPromise({
      try: async () => (workspace ??= await import('@althar/runtime/workerWorkspace')),
      catch: () => said().workers.transportNotLoaded,
    })
    /** The workspace's own tools' port, as the runtime said it before the transport was loaded: told to it once it is. */
    let toolPort: number | undefined
    /**
     * What the runtime gave the workers as it started, most likely before the transport loaded: given it as it loads, the latest
     * of each. Without them a worker that keeps task folders was never told which to let go, or to tear them down, a task's
     * folder never opened there as its setup says, and a worker fetched each repository from the workspace.
     */
    const given = new Map<Given, (to: WorkerExecutionPlatform) => void>()
    const give = (name: Given, to: (made: WorkerExecutionPlatform) => void) => {
      given.set(name, to)
      if (execution !== undefined) to(execution)
    }
    /**
     * The runs its workers kept going, or may still be at, from before the workspace's last restart or a dropped connection go to
     * what takes them up or reconciles them, once both the worker port and the transport are the workspace's (as the host does).
     * Until then the pool reconciles none of them, so a worker would hold a run's folder, a finished task's too, for good.
     */
    const keepRuns = () => {
      if (listener !== undefined && execution?.kept !== undefined) listener.agentWorkers.keepRuns(execution.kept)
    }
    const platform = (loaded: Workspace) => {
      if (execution !== undefined) return execution
      const made = loaded.workerExecution(
        () => listener?.agentWorkers,
        () => listener,
        () =>
          Effect.gen(function* () {
            if (listener !== undefined) return listener
            if (workspaceId === undefined) return yield* Effect.fail(said().workers.notReady)
            const opening = yield* loaded.openWorkers(paths, workspaceId, connectionChanged).pipe(
              Scope.provide(scope),
              Effect.mapError((error) => error.message),
            )
            listener = opening
            keepRuns()
            opened?.(opening.port)
            return opening
          }),
      )
      execution = made
      if (toolPort !== undefined) made.workspaceTools?.(toolPort)
      for (const to of given.values()) to(made)
      // The workspace's names at Althar's relay, given before its workers loaded: theirs now.
      made.relayNames?.(atRelay)
      keepRuns()
      return made
    }
    const loaded = exists ? yield* load.pipe(Effect.catch((message) => Effect.as(Effect.logWarning(message), undefined))) : undefined
    // Each call goes to the worker transport once it is loaded; until then the workspace takes no workers, and adding one loads it.
    const notYet = (command: string) => new AgentStartFailed({ command, reason: said().workers.noneYet })
    const unloaded = () => new AgentRequestFailed({ method: 'folder', failure: 'transient', message: said().workers.noneYet })
    const delegating: Delegating = {
      wantAgents: (ids) => execution?.wantAgents?.(ids),
      wantServerPrograms: (programs) => execution?.wantServerPrograms?.(programs),
      // Not loaded, no worker is connected.
      serverPrograms: (workerId) => execution?.serverPrograms?.(workerId),
      relayNames: (names) => {
        atRelay = names
        execution?.relayNames?.(names)
      },
      list: (projectId) => execution?.list(projectId) ?? [],
      enrolled: () => execution?.enrolled?.() ?? null,
      addresses: () => execution?.addresses?.() ?? null,
      // Not loaded: the profile keeps no worker configuration, so the workspace adds them itself.
      adds: () => execution?.adds?.() ?? true,
      revoke: (workerId) => (execution?.revoke === undefined ? Effect.fail(said().workers.takesNone) : execution.revoke(workerId)),
      update: (workerId, anyway) =>
        execution?.update === undefined ? Effect.fail(said().workers.takesNone) : execution.update(workerId, anyway),
      cancelUpdate: (workerId) =>
        execution?.cancelUpdate === undefined ? Effect.fail(said().workers.takesNone) : execution.cancelUpdate(workerId),
      // Not loaded, no worker is connected: the workspace names no release to bring them to.
      release: () => execution?.release?.(),
      fetchesFrom: (find) => give('fetchesFrom', (made) => made.fetchesFrom?.(find)),
      ownedOn: (find) => give('ownedOn', (made) => made.ownedOn?.(find)),
      openingOn: (find) => give('openingOn', (made) => made.openingOn?.(find)),
      setAsideOn: (tell) => give('setAsideOn', (made) => made.setAsideOn?.(tell)),
      tornOn: (tell) => give('tornOn', (made) => made.tornOn?.(tell)),
      admin: {
        add: (input) => Effect.flatMap(load, (loading) => platform(loading).admin!.add(input)),
        code: (name) => Effect.flatMap(load, (loading) => platform(loading).admin!.code(name)),
        assign: (workerId, projectIds) => Effect.flatMap(load, (loading) => platform(loading).admin!.assign(workerId, projectIds)),
      },
      open: (input) => (execution === undefined ? Effect.fail(notYet(input.providerId)) : execution.open(input)),
      openReviewer: (input) =>
        execution?.openReviewer === undefined ? Effect.fail(notYet(input.providerId)) : execution.openReviewer(input),
      openHelper: (input) => (execution?.openHelper === undefined ? Effect.fail(notYet(input.providerId)) : execution.openHelper(input)),
      startCommand: (input) => (execution?.startCommand === undefined ? Effect.fail(notYet(input.command)) : execution.startCommand(input)),
      readFile: (input) => (execution?.readFile === undefined ? Effect.fail(unloaded()) : execution.readFile(input)),
      readFilePart: (input) => (execution?.readFilePart === undefined ? Effect.fail(unloaded()) : execution.readFilePart(input)),
      // Not loaded, nothing of any task is on a worker: the workspace's copy is all of it.
      pushFrom: (input) => (execution?.pushFrom === undefined ? Effect.succeed('here' as const) : execution.pushFrom(input)),
      // As with pushFrom: the workspace pushes its own copy.
      pushBranch: (input) => (execution?.pushBranch === undefined ? Effect.succeed('here' as const) : execution.pushBranch(input)),
      checkRepository: (workerId, url, header) =>
        execution?.checkRepository === undefined ? Effect.fail(said().workers.noneYet) : execution.checkRepository(workerId, url, header),
      bringRefs: (input) => (execution?.bringRefs === undefined ? Effect.fail(unloaded()) : execution.bringRefs(input)),
      // The rest as the transport has them: without them a finished task's folder there never settled, a run no lead holds
      // was never stopped, and a terminal, a canvas or a move never reached the worker. Not loaded, nothing is open on one.
      openTerminal: (input) => (execution?.openTerminal === undefined ? Effect.fail(notYet('terminal')) : execution.openTerminal(input)),
      workspaceTools: (port) => {
        toolPort = port
        execution?.workspaceTools?.(port)
      },
      held: (workerId) => execution?.held?.(workerId),
      holds: (input) => execution?.holds?.(input) ?? false,
      putFiles: (input) => execution?.putFiles?.(input) ?? Effect.void,
      closeFolder: (input) => execution?.closeFolder?.(input) ?? Effect.succeed({ stopped: 0 }),
      settleFolders: (worktrees) => execution?.settleFolders?.(worktrees),
      bar: (input) => execution?.bar?.(input),
      unbar: (input) => execution?.unbar?.(input),
      placed: (input) => execution?.placed?.(input),
      behind: (worktree) => execution?.behind?.(worktree),
      away: (worktree) => execution?.away?.(worktree),
      resumeOf: (workerId, folderId) => execution?.resumeOf?.(workerId, folderId),
      reserve: (workerId, folderId) => execution?.reserve?.(workerId, folderId),
      settle: (workerId) => execution?.settle?.(workerId) ?? false,
    }
    if (loaded !== undefined) platform(loaded)
    return {
      execution: delegating,
      /** The worker port's door for a worker that came through Althar's relay: none until the port is open. */
      inject: () => listener?.inject ?? null,
      listen: (id: string) =>
        Effect.gen(function* () {
          workspaceId = id
          if (loaded === undefined) return undefined
          const listening = yield* loaded.listenWorkers(paths, id, connectionChanged)
          if (listening === undefined) return undefined
          listener = listening
          keepRuns()
          yield* Effect.addFinalizer(() =>
            Effect.sync(() => {
              if (listener === listening) listener = undefined
            }),
          )
          return listening.port
        }).pipe(Scope.provide(scope)),
    }
  })
