import { type ReactNode, useState } from 'react'

import type { AgentStatus, Status } from '@althar/contracts'
import { BrandMark, Icon } from '@althar/ui/foundations'
import { Button } from '@althar/ui/primitives'
import { SettingItem, SettingItems } from '@althar/ui/setup'

import { canCall } from '../../../data/client'
import { useServices } from '../../../data/Services'
import { agentLineOf, brandOf } from '../../../shared/models/agents'
import { useHomeName } from '../../../shared/words/homeName'
import s from './AgentsSection.module.css'

/*
 * The agents Althar runs that aren't on the home yet, under More agents: a module each, its mark, its name, who makes it
 * and about how big Althar's download of it is, and at its end the way to have it: Althar's own download, where Althar fetches it and the home lets
 * this window ask, else its maker's guide. The easiest first: those Althar downloads, then those their makers install,
 * and last those with no build for the home's computer. Pressed, one opens in place as the agents above do, to its page,
 * where one installed by hand is looked for again. Installed, it goes up among them.
 */

export const text = {
  label: 'Agents to install',
  download: 'Download',
  downloadOf: (agent: string) => `Download ${agent}`,
  downloading: 'Downloading…',
  failed: 'Didn’t download',
  tryAgain: 'Try again',
  guide: 'How to install',
  guideOf: (agent: string) => `How to install ${agent}`,
  size: (size: string) => `about ${size}`,
  noBuild: (where: string) => `no build for ${where}`,
}

/** It is on the home, or needs nothing there: Copilot reached directly is signed in from here alone. */
export const present = (agent: AgentStatus) => agent.installed || agent.id === 'copilot-direct'

/** Its mark, on the module's round: its brand's, else a plug. */
export const markOf = (agent: AgentStatus) => {
  const brand = brandOf(agent.id)
  return brand === undefined ? <Icon name="plug" size={15} /> : <BrandMark brand={brand} size={16} />
}

/** Those still to install, the easiest first; an agent that couldn't be checked stays with the others, where its page says why. */
export const toInstallOf = (agents: ReadonlyArray<AgentStatus>, installs: boolean) => {
  const rank = (agent: AgentStatus) => (agent.noBuild === true ? 3 : installs && agent.download !== null ? 0 : agent.guide !== null ? 1 : 2)
  return agents.filter((agent) => !present(agent) && agent.problem === null).toSorted((a, b) => rank(a) - rank(b))
}

/** What it needs of how the agents stand, as the start screen reads them: the agents, and their downloads. */
interface Agents {
  readonly status: Status | null
  readonly install: (agentId: string) => Promise<void>
  /** Why a download stopped, by the agent's id. */
  readonly installFailed: Readonly<Record<string, string>>
}

const sentence = (line: string) => line.charAt(0).toUpperCase() + line.slice(1)

export function AgentsToInstall({
  start,
  onOpen,
  children = (list) => list,
}: {
  start: Agents
  onOpen: (id: string) => void
  /** What holds the list, where there is one: none where every agent is on the home already. */
  children?: (list: ReactNode) => ReactNode
}) {
  const { name: where } = useHomeName()
  const { client } = useServices()
  // Downloaded where the home lets this window: another computer's home is told its guide instead.
  const installs = canCall(client, 'InstallAgent')
  // The one pressed shows it downloads at once, before the home says it has started.
  const [started, setStarted] = useState<string | null>(null)
  const download = (agentId: string) => {
    setStarted(agentId)
    void start.install(agentId).finally(() => setStarted((now) => (now === agentId ? null : now)))
  }
  const agents = toInstallOf(start.status?.agents ?? [], installs)
  if (agents.length === 0) return null
  return children(
    <SettingItems label={text.label}>
      {agents.map((agent) => {
        const downloading = started === agent.id || agent.download?.installing === true
        const failed = !downloading && start.installFailed[agent.id] !== undefined
        const fetches = installs && agent.download !== null && agent.noBuild !== true
        // Who makes it, then about how big Althar's download is, or that it downloads now.
        const how =
          agent.noBuild === true
            ? text.noBuild(where)
            : downloading
              ? text.downloading
              : fetches
                ? text.size(agent.download!.size)
                : undefined
        const maker = agentLineOf({ id: agent.id, version: null })
        const line = maker === undefined ? (how === undefined ? undefined : sentence(how)) : how === undefined ? maker : `${maker} · ${how}`
        const control = fetches ? (
          <Button
            size="small"
            icon="download"
            busy={downloading}
            aria-label={text.downloadOf(agent.name)}
            onClick={() => download(agent.id)}
          >
            {failed ? text.tryAgain : text.download}
          </Button>
        ) : agent.guide !== null && agent.noBuild !== true ? (
          <Button
            size="small"
            variant="quiet"
            trailingIcon="external"
            aria-label={text.guideOf(agent.name)}
            onClick={() => window.open(agent.guide!, '_blank')}
          >
            {text.guide}
          </Button>
        ) : undefined
        return (
          <SettingItem
            key={agent.id}
            className={agent.noBuild === true ? s.quieter : undefined}
            mark={markOf(agent)}
            name={agent.name}
            {...(failed ? { detail: <span className={s.failedLine}>{text.failed}</span> } : line === undefined ? {} : { detail: line })}
            // In a column of one width, so the chevrons stand in a line whatever the way to have it.
            control={<span className={s.get}>{control}</span>}
            onOpen={() => onOpen(agent.id)}
          />
        )
      })}
    </SettingItems>,
  )
}
