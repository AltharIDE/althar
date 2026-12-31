import { useQuery } from '@tanstack/react-query'
import { useCallback, useEffect, useRef, useState } from 'react'

import type { AgentTools, NewServer, SyncedAgent, ToolRole } from '@althar/contracts'

import { keys, reads } from '../../../data/reads'
import { canCall, messageOf } from '../../../data/client'
import { useServices } from '../../../data/Services'

/*
 * The person's MCP servers and skills, as Settings shows them (ADR-097): the
 * roles each gets and the projects whose marks are pressed in or out, adding and
 * removing a server, and the two sync switches. Each change goes to the runtime
 * and the view is read again from what it kept, as sync writes into the
 * person's own files and only it knows what went through; what didn't is said
 * in its words. As the servers open, each agent is asked through its own
 * command how its servers stand (signed in, failed to start); that reads, and
 * what it says shows on the tiles when it is back. As the skills or the agents
 * open, what of the person's own setup Claude Code and Codex load is read again.
 */

export interface AgentToolsModel {
  readonly tools: AgentTools | undefined
  readonly loadFailed: boolean
  /** Why they couldn't be read, in the runtime's words; null where they were. */
  readonly loadError: string | null
  readonly reload: () => void
  readonly error: string | null
  /** A call to a command under way that the person waits on: adding or removing a server. */
  readonly busy: boolean
  /** `seen`: a repository's own server as its open sheet read it, its set-up and what it runs; else as its row has it. */
  readonly setRoles: (
    kind: 'server' | 'skill',
    name: string,
    roles: ReadonlyArray<ToolRole>,
    repository?: string | null,
    seen?: { readonly setUp: string; readonly runs: string },
  ) => void
  readonly setInProject: (kind: 'server' | 'skill', name: string, projectId: string, on: boolean) => void
  readonly setSync: (kind: 'server' | 'skill', on: boolean, takeBack: boolean) => void
  readonly keep: (kind: 'server' | 'skill', agent: SyncedAgent, name: string, out: boolean) => void
  readonly pick: (kind: 'server' | 'skill', name: string, way: SyncedAgent | 'apart') => void
  readonly undo: (id: string) => void
  readonly signIn: (agent: SyncedAgent, name: string) => void
  /** Adds a server to each agent given, in its own file; the words of why, where it couldn't be, else null. */
  readonly add: (server: NewServer, agents: ReadonlyArray<SyncedAgent>) => Promise<string | null>
  /** Takes a server out of every agent's file that has it; the words of why, where it couldn't be, else null. */
  readonly remove: (name: string) => Promise<string | null>
}

const said = (error: unknown) => (error instanceof Error ? error.message : String(error))

/** The agents are asked how their servers stand at most this often as the person opens the servers. */
const CHECK_EVERY = 5 * 60_000

export const useAgentTools = (options: { readonly check?: boolean; readonly setup?: boolean } = {}): AgentToolsModel => {
  const { client, cache } = useServices()
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const query = useQuery(reads(client).agentTools(null))
  const reload = useCallback(() => void cache.invalidateQueries({ queryKey: ['agentTools'] }), [cache])

  // Asked once as the servers open, and again at most every few minutes: the agents' own commands start each server to see.
  const checked = useRef<number | null>(null)
  const enabled = query.data?.enabled === true
  const last = query.data?.checkedAt ?? null
  useEffect(() => {
    if (options.check !== true || !enabled || checked.current !== null) return
    const age = last === null ? Number.POSITIVE_INFINITY : Date.now() - new Date(last).getTime()
    checked.current = Date.now()
    if (age < CHECK_EVERY) return
    client.checkServers().then(reload, () => undefined)
  }, [client, enabled, last, options.check, reload])

  // What of the person's own setup their agents load: read again each time the skills or the agents open, so a file
  // they fixed shows fixed. The runtime asks the agents themselves at most every few minutes, off the thread that
  // answers; what was there shows meanwhile, and the marks change once it is back. A workspace from before it has no check.
  const setupChecked = useRef(false)
  useEffect(() => {
    if (options.setup !== true || !enabled || setupChecked.current || !canCall(client, 'CheckSetup')) return
    setupChecked.current = true
    client.checkSetup().then(reload, () => undefined)
  }, [client, enabled, options.setup, reload])

  const after = useCallback(
    (change: Promise<unknown>) => {
      setError(null)
      void change.then(reload, (failed: unknown) => {
        setError(said(failed))
        reload()
      })
    },
    [reload],
  )
  const shown = useCallback(
    (
      kind: 'server' | 'skill',
      name: string,
      repository: string | null,
      change: (row: AgentTools['servers'][number]) => AgentTools['servers'][number],
    ) =>
      cache.setQueryData<AgentTools>(keys.agentTools(null), (was) =>
        was === undefined
          ? was
          : {
              ...was,
              [kind === 'server' ? 'servers' : 'skills']: (kind === 'server' ? was.servers : was.skills).map((row) =>
                row.name === name && row.repository === repository ? change(row) : row,
              ),
            },
      ),
    [cache],
  )
  const changing = useCallback(
    (work: () => Promise<unknown>) => {
      setBusy(true)
      setError(null)
      return work().then(
        () => {
          setBusy(false)
          reload()
          return null
        },
        (failed: unknown) => {
          setBusy(false)
          reload()
          return said(failed)
        },
      )
    },
    [reload],
  )
  return {
    tools: query.data,
    loadFailed: query.isError,
    loadError: query.isError ? messageOf(query.error) : null,
    reload,
    error,
    busy,
    setRoles: (kind, name, roles, repository = null, seen) => {
      // A repository's own server is turned on as what the person sees sets it up: another by now is refused, and read again.
      const setUp =
        kind === 'server' && repository !== null
          ? (seen?.setUp ?? query.data?.servers.find((row) => row.name === name && row.repository === repository)?.setUp)
          : undefined
      // Its row takes the set-up the roles were chosen for with them, so it never shows them beside another.
      shown(kind, name, repository, (row) => ({
        ...row,
        roles: [...roles],
        ...(seen === undefined ? {} : { setUp: seen.setUp, about: seen.runs }),
      }))
      after(client.setToolRoles({ kind, name, roles, projectId: null, repository, ...(setUp === undefined ? {} : { setUp }) }))
    },
    setInProject: (kind, name, projectId, on) => {
      shown(kind, name, null, (row) => ({ ...row, offIn: on ? row.offIn.filter((id) => id !== projectId) : [...row.offIn, projectId] }))
      after(client.setToolInProject({ kind, name, projectId, on }))
    },
    // The switch turns at once; what it copied or took back shows once the runtime has it and the tools are read again.
    setSync: (kind, on, takeBack) => {
      const key = kind === 'server' ? 'serverSync' : 'skillSync'
      cache.setQueryData<AgentTools>(keys.agentTools(null), (was) => (was === undefined ? was : { ...was, [key]: { ...was[key], on } }))
      after(client.setToolSync({ kind, on, takeBack }))
    },
    /* oxlint-disable althar/press-at-once -- Not instant yet: what each changes shows once the runtime has it and the tools are read again. */
    keep: (kind, agent, name, out) => after(client.setToolKeptOut({ kind, agent, name, out })),
    pick: (kind, name, way) => after(client.pickToolWay({ kind, name, way })),
    undo: (id) => after(client.undoToolSync({ id })),
    signIn: (agent, name) => after(client.signInToolServer({ agent, name })),
    /* oxlint-enable althar/press-at-once */
    // oxlint-disable-next-line althar/press-at-once -- A dialog the runtime checks (a server's name, what it starts): it stays open, busy, so a refusal lands at its field.
    add: (server, agents) => changing(() => client.addServer({ server, agents })),
    // oxlint-disable-next-line althar/press-at-once -- Not instant yet: busy from the press, the server goes once the runtime has removed it and the tools are read again.
    remove: (name) => changing(() => client.removeServer({ name })),
  }
}
