import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'

import type { NewServer, SyncedAgent } from '@althar/contracts'
import { Button, Notice } from '@althar/ui'

import { useServices } from '../../data/services'
import { device } from '../../shared/device'
import { useHomeName } from '../homes/useHomes'
import s from './Settings.module.css'
import type { useAgentTools } from './useAgentTools'

/*
 * A home is another computer, often another account, so the MCP servers the
 * person's agents have here aren't there, and a task on the home went
 * without what a task here has. A window on the home names, at the head of
 * its MCP servers, those this computer's agents have that the home's don't,
 * and adds them there in one press: each into the home's agents' own
 * settings, as this computer's agents keep it, tokens too, so it is the
 * person's own there as here. Added, the home's list has them and the line
 * goes. Nothing shows in this computer's own window, or where nothing's
 * missing.
 */

export const fromThisComputerText = {
  missing: (names: ReadonlyArray<string>, home: string) => `On ${device.this}, not on ${home}: ${namesOf(names)}`,
  adding: (names: ReadonlyArray<string>, home: string) => `Adding ${namesOf(names)} to ${home}`,
  goes: 'Each goes as your agents keep it here, tokens included.',
  add: (count: number, home: string) => (count === 1 ? `Add it to ${home}` : `Add them to ${home}`),
}

/** A few names, in words: one, two, three, then how many more. */
const namesOf = (names: ReadonlyArray<string>) => {
  const shown = names.length > 4 ? [...names.slice(0, 3), `${names.length - 3} more`] : names
  return shown.length === 1 ? (shown[0] ?? '') : `${shown.slice(0, -1).join(', ')} and ${shown.at(-1) ?? ''}`
}

/** This computer's servers the home's agents don't have, by name. */
export const missingOn = (here: ReadonlyArray<NewServer>, there: ReadonlyArray<{ readonly name: string }>): ReadonlyArray<NewServer> => {
  const has = new Set(there.map((one) => one.name))
  return here.filter((one) => !has.has(one.name))
}

/**
 * The home's agents a server is added to: those signed in there, where they'll run it. Where none is yet, OpenCode's,
 * whose settings Althar writes without its program: every role gets a server from any one agent's settings.
 */
export const addedTo = (agents: ReadonlyArray<{ readonly id: string; readonly signedIn?: boolean }>): ReadonlyArray<SyncedAgent> => {
  const signedIn = agents.filter((one) => one.signedIn === true).map((one) => one.id as SyncedAgent)
  return signedIn.length > 0 ? signedIn : ['opencode']
}

export function FromThisComputer({
  model,
  agents,
}: {
  model: ReturnType<typeof useAgentTools>
  agents: ReadonlyArray<{ readonly id: string; readonly signedIn?: boolean }>
}) {
  const { client, host } = useServices()
  const { name: home } = useHomeName()
  const read = host.homes?.thisComputerServers
  const remote = client.connection !== undefined && read !== undefined
  const here = useQuery({
    queryKey: ['homes', 'this-computer-servers'],
    queryFn: () => read?.() ?? Promise.resolve([]),
    enabled: remote,
  })
  // What is being added, shown at once in place of what's missing; and why one wasn't, where one wasn't.
  const [adding, setAdding] = useState<ReadonlyArray<string>>([])
  const [failed, setFailed] = useState<string | null>(null)
  const missing =
    model.tools === undefined
      ? []
      : missingOn(
          here.data ?? [],
          model.tools.servers.filter((one) => one.repository === null),
        )
  if (!remote || (missing.length === 0 && adding.length === 0 && failed === null)) return null
  const add = () => {
    const to = addedTo(agents)
    setFailed(null)
    setAdding(missing.map((one) => one.name))
    // One after another, as each writes the home's agents' settings.
    void missing
      .reduce<Promise<ReadonlyArray<string>>>(
        (before, server) => before.then(async (said) => [...said, ...[await model.add(server, to)].filter((why) => why !== null)]),
        Promise.resolve([]),
      )
      .then((said) => {
        setAdding([])
        setFailed(said.length === 0 ? null : said.join(' '))
      })
  }
  const names = adding.length > 0 ? adding : missing.map((one) => one.name)
  return (
    <Notice
      icon="computer"
      title={adding.length > 0 ? fromThisComputerText.adding(names, home) : fromThisComputerText.missing(names, home)}
      className={s.fromHere}
    >
      <span className={s.fromHereRow}>
        <span>{failed ?? fromThisComputerText.goes}</span>
        {missing.length > 0 && adding.length === 0 && (
          <Button size="small" onClick={add}>
            {fromThisComputerText.add(missing.length, home)}
          </Button>
        )}
      </span>
    </Notice>
  )
}
