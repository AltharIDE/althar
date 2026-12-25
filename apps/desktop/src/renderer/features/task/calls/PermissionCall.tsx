import { useState } from 'react'

import type { AttentionRequest } from '@althar/contracts'
import { LinkButton } from '@althar/ui/primitives'
import { Permission, type PermissionFocus, Permissions } from '@althar/ui/thread'
import { words } from '@althar/words'

import { permissionOf, type Reply, replyOf, waitedWords } from '../../../shared/calls/permissions'

/*
 * What the rules keep for the person: an agent's action that waits for them
 * to allow it once or always, or not, with a note or never again
 * (ADR-018). In a task's thread several wait as a stack, with Allow all;
 * in the dock beside the board, one. One the project always asks about
 * offers no "always allow", and says so, with a way out where the screen
 * has one: allowing everything on the task (ADR-043), or the rules.
 */

export const text = words.app.task.permission

/** The ways out of what the project always asks about, where the screen offers them. */
export interface WayOut {
  /** Allows everything on the task: what waits on it, this card among them, goes ahead. */
  readonly onAllowEverything?: () => void
  /** Opens the project's rules. */
  readonly onRules?: () => void
}

/** Why a card the project always asks about has no "always allow", with the ways out. */
function Held({ project, wayOut }: { project: string; wayOut: WayOut }) {
  const ways = [
    wayOut.onAllowEverything && (
      <LinkButton key="all" onClick={wayOut.onAllowEverything}>
        {text.allowEverything}
      </LinkButton>
    ),
    wayOut.onRules && (
      <LinkButton key="rules" onClick={wayOut.onRules}>
        {text.rules}
      </LinkButton>
    ),
  ].filter(Boolean)
  return (
    <>
      {text.held(project)}
      {ways.map((way, i) => (
        <span key={i}>
          {i === 0 ? ' ' : ' · '}
          {way}
        </span>
      ))}
    </>
  )
}

/** The answers to a call that didn't go through: how many, and what the person wrote with the last. */
interface Refused {
  readonly times: number
  readonly note?: string
}

/** A call as its card shows it, saying why it has no "always allow" where the project always asks about it, with what the person wrote where their no didn't go through. */
const cardOf = (request: AttentionRequest, project: string, wayOut: WayOut, refused: Refused | undefined) => ({
  ...permissionOf(request),
  memory: `permission:${request.id}`,
  ...(refused === undefined ? {} : { refused: refused.times, ...(refused.note === undefined ? {} : { unsent: refused.note }) }),
  ...(waitedWords(request, Date.now()) === undefined ? {} : { waited: waitedWords(request, Date.now()) }),
  ...(request.held === true ? { held: <Held project={project} wayOut={wayOut} /> } : {}),
})

/** Answers a call: allowed or refused, with what to do instead, and kept as a rule by the scope of an always; false where it didn't go through. */
export type AnswerCall = (
  attentionId: string,
  decision: Reply['decision'],
  reason?: string,
  always?: Reply['always'],
) => void | Promise<unknown>

/**
 * Sends answers, and counts those that don't go through, by call, so it can
 * be answered again: the kit's card keeps an answer once given, the runtime
 * only once it took it. What the person wrote with it is there again to send.
 */
const useAnswers = (onAnswer: AnswerCall) => {
  const [refused, setRefused] = useState<ReadonlyMap<string, Refused>>(new Map())
  const send = (attentionId: string, reply: Reply) =>
    void Promise.resolve(onAnswer(attentionId, reply.decision, reply.reason, reply.always)).then((through) => {
      if (through !== false) return
      const { reason } = reply
      setRefused((now) =>
        new Map(now).set(attentionId, { times: (now.get(attentionId)?.times ?? 0) + 1, ...(reason ? { note: reason } : {}) }),
      )
    })
  // oxlint-disable-next-line althar/press-at-once -- The kit's card shows the answer from the press; this only counts one that didn't go through.
  return { refused, send }
}

/** Takes focus as the cards first show; started afresh after an answer that didn't go through, only while nothing else has it, so it never takes it back from what the person moved on to. */
const afresh = (focus: PermissionFocus | undefined, round: number) => (round === 0 || !focus ? focus : 'idle')

export function PermissionCall({
  request,
  project,
  onAnswer,
  focusOnMount,
  wayOut = {},
}: {
  request: AttentionRequest
  project: string
  onAnswer: AnswerCall
  /** Takes focus as it shows, so Enter answers it (the kit's `PermissionFocus`). */
  focusOnMount?: PermissionFocus
  wayOut?: WayOut
}) {
  const { refused, send } = useAnswers(onAnswer)
  const again = refused.get(request.id)
  const round = again?.times ?? 0
  return (
    <Permission
      key={round}
      {...cardOf(request, project, wayOut, again)}
      project={project}
      focusOnMount={afresh(focusOnMount, round)}
      onAnswer={(answer) => send(request.id, replyOf(answer))}
    />
  )
}

/** The task's permission calls, as one stack: each answer goes back to its own agent. */
export function PermissionCalls({
  requests,
  project,
  onAnswer,
  focusOnMount,
  wayOut = {},
}: {
  requests: ReadonlyArray<AttentionRequest>
  project: string
  onAnswer: AnswerCall
  /** The first card takes focus as it shows, so Enter answers it; the kit's `PermissionFocus`. */
  focusOnMount?: PermissionFocus
  wayOut?: WayOut
}) {
  const { refused, send } = useAnswers(onAnswer)
  if (requests.length === 0) return null
  return (
    <Permissions
      items={requests.map((request) => cardOf(request, project, wayOut, refused.get(request.id)))}
      project={project}
      focusOnMount={focusOnMount}
      onAnswer={(request, answer) => send(request.id, replyOf(answer))}
    />
  )
}
