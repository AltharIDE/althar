import type { ReactNode } from 'react'

import type { AgentStatus } from '@althar/contracts'
import { Pickers, PlacePick } from '@althar/ui/composer'
import { Ideas } from '@althar/ui/home'
import type { ChatBarProject } from '@althar/ui/screens'

import { DraftComposer } from '../../shared/composer/DraftComposer'
import { draftKey, useDraftWords } from '../../shared/composer/drafts'
import { ModelChoice } from '../../shared/models/ModelChoice'
import type { AskModel, ChatPlace } from './useAsk'

/*
 * The home's place to ask (useAsk): an idea of what to ask over the composer,
 * which comes in by itself while nothing is written, and the composer, with
 * where it goes and, for a chat on no project, who answers.
 */

export const askText = {
  placeholder: 'Ask anything',
  placeholderIn: (project: string) => `Ask anything in ${project}`,
  /** Whose pick the model picker is. */
  lead: 'Chat',
  needsAgent: 'No agent is signed in. Sign one in from Settings.',
}

export function HomeAsk({
  model,
  projects,
  chats,
  agents,
  agentsKnown,
  notice,
}: {
  model: AskModel
  projects: ReadonlyArray<ChatBarProject>
  chats: ChatPlace | null
  /** The agents that can answer a chat on no project. */
  agents: ReadonlyArray<AgentStatus>
  /** Whether the agents are read: none before they are isn't none at all. */
  agentsKnown: boolean
  /** Why what was asked didn't go, over the composer. */
  notice?: ReactNode
}) {
  const resting = useDraftWords(draftKey.home, (text) => text.trim() === '')
  const project = projects.find((one) => one.id === model.place)
  const noAgent = model.place === null && agentsKnown && agents.length === 0
  return (
    <>
      <Ideas ideas={model.ideas} resting={resting} onTake={model.take} />
      <DraftComposer
        draft={draftKey.home}
        onSubmit={(body) => void model.send(body)}
        placeholder={project === undefined ? askText.placeholder : askText.placeholderIn(project.project.name)}
        {...(notice != null ? { notice } : noAgent ? { notice: askText.needsAgent } : {})}
        picker={
          <Pickers>
            <PlacePick
              value={model.place}
              projects={projects}
              {...(chats === null ? {} : { computer: chats.computer })}
              onChange={model.pick}
            />
            {model.place === null && model.lead !== null && (
              <ModelChoice owner={askText.lead} agents={agents} value={model.lead} placement="below" onChange={model.choose} />
            )}
          </Pickers>
        }
      />
    </>
  )
}
