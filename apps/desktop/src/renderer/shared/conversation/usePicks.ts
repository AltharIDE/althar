import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo } from 'react'

import type { AgentCommand, SessionSummary } from '@althar/contracts'
import type { ComposerPick, PickSource } from '@althar/ui/composer'

import { canCall } from '../../data/client'
import { reads } from '../../data/reads'
import { useServices, useWatch } from '../../data/Services'

/*
 * What a `/` at the start of a word picks in a conversation's composer (DEV-276): the skills and commands its agent has,
 * as its session said them, or, before it has, the skills in the folders it reads; never one of Althar's own, which are
 * the composer's commands. Read as the composer opens, from what the runtime already holds, and again as a session starts
 * or its agent says them again, so the list is there the moment `/` is typed and never waits on the agent. A pick is
 * written `/name` in the composer, as the person reads it, and said to the agent as it names it: `$name` to Codex.
 */

export const text = {
  skills: 'Skills',
  commands: (agent: string) => `${agent}’s commands`,
  notStarted: (agent: string) => `${agent} hasn’t started yet. These are the skills in your folders.`,
}

/** What the composer of a conversation picks from, and its words as its agent is to read them. */
export interface Picks {
  /** What the composer's `/` lists: none where the agent has nothing, or the window can't ask its home. */
  readonly sources: ReadonlyArray<PickSource>
  /** The words with each pick in them named as the agent names it. */
  readonly said: (words: string) => string
}

const SIGN = '/'

/**
 * A conversation's picks: its thread's, for the agent the composer sends to (`agentId`), with the session holding the
 * thread, which says its agent's name where it is that one.
 */
export const usePicks = (threadId: string | null, agentId: string | null, session: SessionSummary | null): Picks => {
  const { client } = useServices()
  const cache = useQueryClient()
  const asks = threadId !== null && agentId !== null && canCall(client, 'ListAgentCommands')
  const sessionId = session?.agentId === agentId ? session.id : null
  const read = useQuery({
    ...reads(client).agentCommands(threadId ?? '', agentId ?? '', sessionId),
    enabled: asks,
  })
  const agents = useQuery({ ...reads(client).status(), enabled: asks && sessionId === null }).data?.agents
  const name = (session?.agentId === agentId ? session?.agentName : agents?.find((one) => one.id === agentId)?.name) ?? agentId ?? ''
  // Its agent said what it has again: read again, whichever session of the thread's says it.
  useWatch((event) => {
    if (event._tag === 'Commands' && event.threadId === threadId)
      void cache.invalidateQueries({ queryKey: ['agentCommands', event.threadId] })
  })
  const known = asks ? read.data : undefined
  return useMemo(() => {
    const commands = known?.commands ?? []
    if (commands.length === 0) return { sources: [], said: (words: string) => words }
    const pickOf = (command: AgentCommand): ComposerPick => ({
      name: command.name,
      group: command.skill ? text.skills : text.commands(name),
      icon: command.skill ? 'knowledge' : 'terminal',
      ...(command.description === undefined ? {} : { does: command.description }),
    })
    const picks = [...commands.filter((one) => one.skill), ...commands.filter((one) => !one.skill)].map(pickOf)
    const source: PickSource = { sign: SIGN, picks, ...(known?.started === false ? { note: text.notStarted(name) } : {}) }
    const saidAs = new Map(commands.map((command) => [command.name, command.said]))
    return { sources: [source], said: (words: string) => saidIn(words, saidAs) }
  }, [known, name])
}

/** Each word that is `/` and the name of a pick, whole, as its agent names it. */
export const saidIn = (words: string, saidAs: ReadonlyMap<string, string>): string =>
  words.replace(/(^|\s)\/(\S+)/g, (whole, before: string, name: string) => {
    const said = saidAs.get(name)
    return said === undefined ? whole : `${before}${said}`
  })
