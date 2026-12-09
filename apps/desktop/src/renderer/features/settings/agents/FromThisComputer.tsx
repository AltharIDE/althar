import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'

import type { SyncedAgent } from '@althar/contracts'
import { Icon } from '@althar/ui/foundations'
import { Button } from '@althar/ui/primitives'

import type { OwnSkill, ServerHere } from '../../../../workspaces/workspaces'
import { messageOf } from '../../../data/client'
import { useServices } from '../../../data/Services'
import { device } from '../../../shared/words/device'
import { useWorkspaceName } from '../../../shared/words/workspaceName'
import s from '../setting/Settings.module.css'
import type { useAgentTools } from './useAgentTools'

/*
 * A workspace is another computer, often another account, so the MCP servers and
 * skills the person's agents have here aren't there, and a task on the home
 * went without what a task here has. A window on the home names, at the head
 * of its MCP servers and of its skills, those this computer has that the
 * workspace hasn't, and adds them there in one press: a server into the workspace's
 * agents' own settings as this computer's agents keep it, which main adds
 * once the person says so in a dialog of the system's (main/workspaces/servers.ts),
 * saying which variables the workspace needs set too; a skill added here from
 * GitHub, staged there at the commit the person approved here and approved
 * only where its files are the very ones approved here (their tree's hash),
 * so a commit GitHub now gives otherwise isn't. Added, the workspace's
 * list has them and the line goes. Nothing shows in this computer's own
 * window, or where nothing's missing.
 */

export const fromThisComputerText = {
  missing: {
    servers: (count: number, home: string) =>
      count === 1 ? `An MCP server on ${device.this} isn’t on ${home}` : `${count} MCP servers on ${device.this} aren’t on ${home}`,
    skills: (count: number, home: string) =>
      count === 1 ? `A skill on ${device.this} isn’t on ${home}` : `${count} skills on ${device.this} aren’t on ${home}`,
  },
  adding: (home: string) => `Adding to ${home}…`,
  /** The variables the workspace needs set too, where a server reads one; nothing where none does. */
  servers: (servers: ReadonlyArray<ServerHere>, home: string) =>
    servers
      .filter((one) => one.reads.length > 0)
      .map((one) => `${one.name} reads ${namesOf(one.reads)}: set ${one.reads.length === 1 ? 'it' : 'them'} on ${home} too.`)
      .join(' '),
  skills: 'From GitHub, as you approved them here.',
  add: (home: string) => `Add to ${home}`,
  /** A skill whose commit GitHub no longer gives with the files approved here. */
  changed: (name: string) => `${name} isn’t on GitHub as you approved it here, so it wasn’t added.`,
  /** Past this many, the rest are counted. */
  more: (count: number) => `+${count} more`,
}

/** The names a line shows before it counts the rest. */
const SHOWN = 8

/** A few names, in words: one, two, three, then how many more. */
const namesOf = (names: ReadonlyArray<string>) => {
  const shown = names.length > 4 ? [...names.slice(0, 3), `${names.length - 3} more`] : names
  return shown.length === 1 ? (shown[0] ?? '') : `${shown.slice(0, -1).join(', ')} and ${shown.at(-1) ?? ''}`
}

/** What this computer has that the workspace hasn't, by name. */
export const missingOn = <A extends { readonly name: string }>(
  here: ReadonlyArray<A>,
  there: ReadonlyArray<{ readonly name: string }>,
): ReadonlyArray<A> => {
  const has = new Set(there.map((one) => one.name))
  return here.filter((one) => !has.has(one.name))
}

/**
 * The workspace's agents a server is added to: those signed in there, where they'll run it. Where none is yet, OpenCode's,
 * whose settings Althar writes without its program: every role gets a server from any one agent's settings.
 */
export const addedTo = (agents: ReadonlyArray<{ readonly id: string; readonly signedIn?: boolean }>): ReadonlyArray<SyncedAgent> => {
  const signedIn = agents.filter((one) => one.signedIn === true).map((one) => one.id as SyncedAgent)
  return signedIn.length > 0 ? signedIn : ['opencode']
}

/** What adding them did: those added, and what went wrong with the rest, in words; or nothing, where the person said no. */
interface Added {
  readonly added: ReadonlyArray<string>
  readonly failed: ReadonlyArray<string>
}

/** Each in turn, as each writes the workspace's store: those added, and what went wrong with any, in words. */
const inTurn = <A extends { readonly name: string }>(all: ReadonlyArray<A>, each: (one: A) => Promise<string | null>) =>
  all.reduce<Promise<Added>>(
    (before, one) =>
      before.then(async (so) => {
        const why = await each(one)
        return why === null ? { ...so, added: [...so.added, one.name] } : { ...so, failed: [...so.failed, why] }
      }),
    Promise.resolve({ added: [], failed: [] }),
  )

/** What this computer has, read for a window on a workspace; nothing in this computer's own window. */
const useHere = <A,>(key: string, read: (() => Promise<ReadonlyArray<A>>) | undefined): ReadonlyArray<A> => {
  const { client } = useServices()
  const remote = client.connection !== undefined && read !== undefined
  const here = useQuery({ queryKey: ['workspaces', key], queryFn: () => read?.() ?? Promise.resolve([]), enabled: remote })
  return remote ? (here.data ?? []) : []
}

/**
 * The line: how many are here and not there, each by its name, and adding them there, said at once as it goes and in words
 * where one didn't. What was added stays out of it, so a read from before the press doesn't offer it again.
 */
function Line({
  missing,
  title,
  about,
  add,
}: {
  missing: ReadonlyArray<string>
  title: (count: number, home: string) => string
  about: (names: ReadonlyArray<string>) => string
  add: (names: ReadonlyArray<string>) => Promise<Added>
}) {
  const { name: home } = useWorkspaceName()
  const [adding, setAdding] = useState<ReadonlyArray<string>>([])
  const [added, setAdded] = useState<ReadonlySet<string>>(new Set())
  const [failed, setFailed] = useState<string | null>(null)
  // Held out for as long as the section is open: once the home's list has one, it isn't missing anyway.
  const offered = missing.filter((name) => !added.has(name))
  if (offered.length === 0 && adding.length === 0 && failed === null) return null
  const press = () => {
    setFailed(null)
    setAdding(offered)
    void add(offered).then((so) => {
      setAdded((was) => new Set([...was, ...so.added]))
      setAdding([])
      setFailed(so.failed.length === 0 ? null : so.failed.join(' '))
    })
  }
  const names = adding.length > 0 ? adding : offered
  const more = names.length > SHOWN ? names.length - SHOWN + 1 : 0
  const note = failed ?? about(names)
  return (
    <div role="note" aria-label={title(names.length, home)} className={s.fromHere}>
      <span className={s.fromHereGlyph} aria-hidden>
        <Icon name="computer" size={16} />
      </span>
      <div className={s.fromHereWords}>
        <p className={s.fromHereTitle}>{adding.length > 0 ? fromThisComputerText.adding(home) : title(names.length, home)}</p>
        <ul className={s.fromHereNames}>
          {(more > 0 ? names.slice(0, SHOWN - 1) : names).map((name) => (
            <li key={name}>{name}</li>
          ))}
          {more > 0 && <li className={s.fromHereMore}>{fromThisComputerText.more(more)}</li>}
        </ul>
        {note !== '' && <p className={failed === null ? s.fromHereNote : s.fromHereFailed}>{note}</p>}
      </div>
      {offered.length > 0 && adding.length === 0 && (
        <Button size="small" className={s.fromHereAdd} onClick={press}>
          {fromThisComputerText.add(home)}
        </Button>
      )}
    </div>
  )
}

/**
 * At the head of a workspace's MCP servers: this computer's the workspace's agents don't have, by name. Main adds them, after the
 * person says so in a dialog of the system's, so what their settings write out never reaches this window.
 */
export function ServersFromThisComputer({
  model,
  agents,
}: {
  model: ReturnType<typeof useAgentTools>
  agents: ReadonlyArray<{ readonly id: string; readonly signedIn?: boolean }>
}) {
  const { host } = useServices()
  const { name: home } = useWorkspaceName()
  const here = useHere<ServerHere>('this-computer-servers', host.workspaces?.thisComputerServers)
  const missing =
    model.tools === undefined
      ? []
      : missingOn(
          here,
          model.tools.servers.filter((one) => one.repository === null),
        )
  const adds = host.workspaces?.addThisComputerServers
  return (
    <Line
      missing={missing.map((one) => one.name)}
      title={fromThisComputerText.missing.servers}
      about={(names) =>
        fromThisComputerText.servers(
          missing.filter((one) => names.includes(one.name)),
          home,
        )
      }
      add={async (names) => {
        if (adds === undefined) return { added: [], failed: [] }
        const so = await adds(names, addedTo(agents)).catch((failure: unknown) => ({ cancelled: false, failed: [messageOf(failure)] }))
        model.reload()
        return so.cancelled === true || so.failed.length > 0 ? { added: [], failed: so.failed } : { added: names, failed: [] }
      }}
    />
  )
}

/** At the head of a workspace's skills: those added here from GitHub that the workspace hasn't, each at the commit approved here. */
export function SkillsFromThisComputer({
  there,
  reload,
}: {
  there: ReadonlyArray<{ readonly name: string; readonly repository: string | null }> | undefined
  reload: () => void
}) {
  const { client, host } = useServices()
  const here = useHere<OwnSkill>('this-computer-skills', host.workspaces?.thisComputerSkills)
  // The person's own there: one of a project's repositories of the same name isn't the same skill.
  const missing =
    there === undefined
      ? []
      : missingOn(
          here,
          there.filter((one) => one.repository === null),
        )
  return (
    <Line
      missing={missing.map((one) => one.name)}
      title={fromThisComputerText.missing.skills}
      about={() => fromThisComputerText.skills}
      add={(names) =>
        inTurn(
          missing.filter((one) => names.includes(one.name)),
          async (skill): Promise<string | null> => {
            try {
              // At the commit approved here, whose files on the home's card must be the very ones approved here before it is approved there.
              const card = await client.stageSkill({ repo: skill.repo, ref: skill.sha, subpath: skill.subpath })
              if (card.source.sha !== skill.sha || card.treeHash !== skill.treeHash || !card.installable)
                return fromThisComputerText.changed(skill.name)
              const { repo, ref, sha, subpath } = card.source
              await client.approveSkill({ id: card.id, repo, ref, sha, subpath, treeHash: card.treeHash, replace: false })
              return null
            } catch (failure) {
              return messageOf(failure)
            }
          },
        ).finally(reload)
      }
    />
  )
}
