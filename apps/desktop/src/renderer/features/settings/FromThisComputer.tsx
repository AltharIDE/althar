import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'

import type { NewServer, SyncedAgent } from '@althar/contracts'
import { Button, Notice } from '@althar/ui'

import type { OwnSkill } from '../../../homes'
import { messageOf } from '../../data/client'
import { useServices } from '../../data/services'
import { device } from '../../shared/device'
import { useHomeName } from '../homes/useHomes'
import s from './Settings.module.css'
import type { useAgentTools } from './useAgentTools'

/*
 * A home is another computer, often another account, so the MCP servers and
 * skills the person's agents have here aren't there, and a task on the home
 * went without what a task here has. A window on the home names, at the head
 * of its MCP servers and of its skills, those this computer has that the
 * home hasn't, and adds them there in one press: a server into the home's
 * agents' own settings as this computer's agents keep it, tokens too; a
 * skill added here from GitHub, at the very commit the person approved
 * here. Added, the home's list has them and the line goes. Nothing shows in
 * this computer's own window, or where nothing's missing.
 */

export const fromThisComputerText = {
  missing: (names: ReadonlyArray<string>, home: string) => `On ${device.this}, not on ${home}: ${namesOf(names)}`,
  adding: (names: ReadonlyArray<string>, home: string) => `Adding ${namesOf(names)} to ${home}`,
  servers: (count: number) => `${count === 1 ? 'It goes' : 'Each goes'} as your agents keep it here, tokens included.`,
  skills: (count: number) => `${count === 1 ? 'From' : 'Each from'} GitHub, at the version you approved here.`,
  add: (count: number, home: string) => (count === 1 ? `Add it to ${home}` : `Add them to ${home}`),
  /** A skill whose commit GitHub no longer gives as it was approved here. */
  changed: (name: string) => `${name} isn’t on GitHub as you approved it here, so it wasn’t added.`,
}

/** A few names, in words: one, two, three, then how many more. */
const namesOf = (names: ReadonlyArray<string>) => {
  const shown = names.length > 4 ? [...names.slice(0, 3), `${names.length - 3} more`] : names
  return shown.length === 1 ? (shown[0] ?? '') : `${shown.slice(0, -1).join(', ')} and ${shown.at(-1) ?? ''}`
}

/** What this computer has that the home hasn't, by name. */
export const missingOn = <A extends { readonly name: string }>(
  here: ReadonlyArray<A>,
  there: ReadonlyArray<{ readonly name: string }>,
): ReadonlyArray<A> => {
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

/** Each in turn, as each writes the home's settings or store: what went wrong with any, in words. */
const inTurn = <A,>(all: ReadonlyArray<A>, each: (one: A) => Promise<string | null>) =>
  all.reduce<Promise<ReadonlyArray<string>>>(
    (before, one) => before.then(async (said) => [...said, ...[await each(one)].filter((why): why is string => why !== null)]),
    Promise.resolve([]),
  )

/** What this computer has, read for a window on a home; nothing in this computer's own window. */
const useHere = <A,>(key: string, read: (() => Promise<ReadonlyArray<A>>) | undefined): ReadonlyArray<A> => {
  const { client } = useServices()
  const remote = client.connection !== undefined && read !== undefined
  const here = useQuery({ queryKey: ['homes', key], queryFn: () => read?.() ?? Promise.resolve([]), enabled: remote })
  return remote ? (here.data ?? []) : []
}

/** The line: what's here and not there, and adding it there, said at once as it goes and in words where one didn't. */
function Line({
  missing,
  about,
  add,
}: {
  missing: ReadonlyArray<string>
  about: (count: number) => string
  add: () => Promise<ReadonlyArray<string>>
}) {
  const { name: home } = useHomeName()
  const [adding, setAdding] = useState<ReadonlyArray<string>>([])
  const [failed, setFailed] = useState<string | null>(null)
  if (missing.length === 0 && adding.length === 0 && failed === null) return null
  const press = () => {
    setFailed(null)
    setAdding(missing)
    void add().then((said) => {
      setAdding([])
      setFailed(said.length === 0 ? null : said.join(' '))
    })
  }
  const names = adding.length > 0 ? adding : missing
  return (
    <Notice
      icon="computer"
      title={adding.length > 0 ? fromThisComputerText.adding(names, home) : fromThisComputerText.missing(names, home)}
      className={s.fromHere}
    >
      <span className={s.fromHereRow}>
        <span>{failed ?? about(names.length)}</span>
        {missing.length > 0 && adding.length === 0 && (
          <Button size="small" onClick={press}>
            {fromThisComputerText.add(missing.length, home)}
          </Button>
        )}
      </span>
    </Notice>
  )
}

/** At the head of a home's MCP servers: this computer's the home's agents don't have. */
export function ServersFromThisComputer({
  model,
  agents,
}: {
  model: ReturnType<typeof useAgentTools>
  agents: ReadonlyArray<{ readonly id: string; readonly signedIn?: boolean }>
}) {
  const { host } = useServices()
  const here = useHere<NewServer>('this-computer-servers', host.homes?.thisComputerServers)
  const missing =
    model.tools === undefined
      ? []
      : missingOn(
          here,
          model.tools.servers.filter((one) => one.repository === null),
        )
  return (
    <Line
      missing={missing.map((one) => one.name)}
      about={fromThisComputerText.servers}
      add={() => {
        const to = addedTo(agents)
        return inTurn(missing, (server) => model.add(server, to))
      }}
    />
  )
}

/** At the head of a home's skills: those added here from GitHub that the home hasn't, each at the commit approved here. */
export function SkillsFromThisComputer({
  there,
  reload,
}: {
  there: ReadonlyArray<{ readonly name: string }> | undefined
  reload: () => void
}) {
  const { client, host } = useServices()
  const here = useHere<OwnSkill>('this-computer-skills', host.homes?.thisComputerSkills)
  const missing = there === undefined ? [] : missingOn(here, there)
  return (
    <Line
      missing={missing.map((one) => one.name)}
      about={fromThisComputerText.skills}
      add={() =>
        inTurn(missing, async (skill): Promise<string | null> => {
          try {
            // At the commit approved here, which the home's card must be of before it is approved there.
            const card = await client.stageSkill({ repo: skill.repo, ref: skill.sha, subpath: skill.subpath })
            if (card.source.sha !== skill.sha || !card.installable) return fromThisComputerText.changed(skill.name)
            await client.approveSkill(card, false)
            return null
          } catch (failure) {
            return messageOf(failure)
          }
        }).finally(reload)
      }
    />
  )
}
