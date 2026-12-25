import { useState } from 'react'

import type { AgentStatus, PlanStep } from '@althar/contracts'

import { draftKey, draftSent, focusDraft, setDraftText } from '../../shared/composer/drafts'
import { sayToCoordinator } from '../../shared/composer/openCoordinator'
import { withQueued } from '../../shared/items/items'
import type { Choice } from '../../shared/models/models'
import { askedBefore, keepAsked } from './asked'
import { asAsked, IN_A_PROJECT, ON_THIS_COMPUTER } from './ideas'

/*
 * The home's place to ask: where it goes, and, for a chat on no project, who
 * answers. Where it goes is the place last asked from, or else no project,
 * a chat on this computer, where the home has one, and else the first
 * project. Asked of a project, the words go to its coordinator, as its own
 * composer would send them, and the person is taken to its conversation,
 * where they show at once; asked of no project, a chat starts (useChats).
 * An idea pressed goes in the composer, a sentence of its own, the caret
 * after it; the ideas follow the place.
 */

/** Where a chat on no project goes on this computer, and the computer's name. */
export interface ChatPlace {
  readonly projectId: string
  readonly computer: string
}

export function useAsk({
  projects,
  chats,
  agents,
  onStart,
  onTalk,
}: {
  /** The projects it can go to, by id, in the home's order. */
  projects: ReadonlyArray<string>
  /** Where a chat on no project goes, where this home has one: not on a home that isn't the person's own computer. */
  chats: ChatPlace | null
  /** The agents that can answer a chat on no project. */
  agents: ReadonlyArray<AgentStatus>
  /** A chat on no project, started with the person's words, on its lead. */
  onStart: (words: string, lead: PlanStep) => void
  /** The project's conversation, where its coordinator has the words. */
  onTalk: (projectId: string) => void
}) {
  const [before] = useState(askedBefore)
  // The person's own picks: undefined for none yet.
  const [picked, setPicked] = useState<string | null | undefined>(before?.place)
  const [chosen, setChosen] = useState<Choice | null>(before?.lead ?? null)
  // The home's own pick, where theirs is gone: a chat on this computer where it has one, else the first project.
  const fallback = chats !== null ? null : (projects[0] ?? null)
  const place: string | null =
    picked === undefined ? fallback : picked === null ? (chats === null ? fallback : null) : projects.includes(picked) ? picked : fallback
  // Nowhere to ask: no chat on this computer, and no project.
  const nowhere = place === null && chats === null
  const first = agents[0]
  const lead: Choice | null =
    (chosen !== null && agents.some((agent) => agent.id === chosen.agentId) ? chosen : null) ??
    (first === undefined ? null : { agentId: first.id, model: null, effort: null })

  /** The words, where the place picked takes them: false where they can't go, so they stay. */
  const send = (body: string) => {
    const words = body.trim()
    if (words === '' || nowhere) return false
    if (place === null) {
      if (lead === null) return false
      keepAsked({ place, lead: chosen })
      onStart(words, { key: 'implement', agentId: lead.agentId, model: lead.model, effort: lead.effort, skipped: false })
      return true
    }
    keepAsked({ place, lead: chosen })
    draftSent(draftKey.home)
    // Given back unsaid, the project left before its view took them, they wait in the home's composer again, after what is written there since; refused, in the project's.
    void sayToCoordinator(place, words).then((said) => {
      if (said === 'unclaimed') setDraftText(draftKey.home, (now) => withQueued(now, words))
    })
    onTalk(place)
    return true
  }

  return {
    place,
    nowhere,
    /** Who answers a chat on no project, as its picker shows it; null where no agent can. */
    lead,
    ideas: place === null ? ON_THIS_COMPUTER : IN_A_PROJECT,
    pick: setPicked,
    choose: setChosen,
    send,
    /** An idea pressed: in the composer, a sentence of its own, to go on with. */
    take: (idea: string) => {
      setDraftText(draftKey.home, asAsked(idea))
      focusDraft(draftKey.home)
    },
  }
}

export type AskModel = ReturnType<typeof useAsk>
