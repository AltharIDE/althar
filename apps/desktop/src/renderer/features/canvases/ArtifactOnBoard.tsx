import { useQueryClient } from '@tanstack/react-query'
import { type ReactNode, useSyncExternalStore } from 'react'

import type { BoardCall, BoardSnapshot, BoardTask } from '@althar/contracts'
import { ArtifactTile, BoardCard, type BoardCardProps } from '@althar/ui/board'
import { TaskStatus } from '@althar/ui/foundations'

import { messageOf } from '../../data/client'
import { keys } from '../../data/reads'
import { useServices } from '../../data/Services'
import { ago } from '../../shared/words/time'
import { useArtifact } from './ArtifactInThread'

/*
 * An artifact's own chat on the board (ADR-104), while it is open: in Running
 * while its chat works, in Needs you while it asks the person something; on
 * no lane otherwise. Before anything is drawn, the board's own card stands
 * for it, said to be an artifact; once there is a version, a tile that is
 * mostly the artifact, still. A question with choices is answered on the
 * tile: the card goes to Running at once, its chat on the answer, and comes
 * back with a line where the answer couldn't go. Pressed, it opens the
 * artifact in its room, never its chat as a task.
 */

export const artifactOnBoardText = {
  drawing: 'Drawing',
  drawingNext: (version: number) => `Drawing v${version}`,
  asks: 'Asks you',
  /** What a permission that can't be undone says after its action. */
  cantUndo: 'Can’t be undone',
  /** A permission to run a command, whose command is long or is all it said: the board never prints it. */
  wantsToRun: 'Wants to run a command',
  /** Any other ask whose own words are long. */
  wantsAllowed: 'Wants to be allowed something',
  failed: (why: string) => `Your answer didn’t go: ${why}`,
}

/* Answers that couldn't go, by their call: the tile says so as it comes back to Needs you. */
const failed = new Map<string, string>()
const heard = new Set<() => void>()
const failedTo = (callId: string, why: string | null) => {
  if (why === null) failed.delete(callId)
  else failed.set(callId, why)
  for (const one of heard) one()
}
const useFailed = (callId: string | undefined) =>
  useSyncExternalStore(
    (changed) => {
      heard.add(changed)
      return () => heard.delete(changed)
    },
    () => (callId === undefined ? undefined : failed.get(callId)),
  )

/** The choices of a question its chat asks, where its first field is one: what the tile offers to answer it with. */
export const choicesOf = (call: BoardCall | null) => {
  const field = call?.question?.fields[0]
  if (call === null || field === undefined || field.type !== 'choice' || field.multiple === true) return null
  return { field: field.id, text: field.question, options: field.options.map((one) => ({ value: one.value, label: one.label })) }
}

/** The props of a card that stands for an artifact's ask: all but how it opens, which is the artifact's. */
type ArtifactAskCard = Omit<BoardCardProps, 'onOpen' | 'current' | 'text'>

/**
 * What a permission its chat asks says in one short line, never its command, nor the title the agent's adapter gave it,
 * which is often the command with a verb in front: what can't be undone, by its action and so; else, for a command, that
 * it wants to run one; else what it said, where that is short. The command is in its chat, where it is decided.
 */
export const askedIn = (call: BoardCall): string => {
  if (call.irreversible !== undefined) return `${call.irreversible.verb}. ${artifactOnBoardText.cantUndo}.`
  if (call.command !== null) return artifactOnBoardText.wantsToRun
  const said = call.title.trim()
  return said === '' || said.includes('\n') || said.length > 60 ? artifactOnBoardText.wantsAllowed : said
}

/**
 * An artifact's chat asking to be allowed something (a permission, or a checkout): the same compact card as a task's,
 * its title, what it asks in a line, and a press to open the artifact in its room, where it is decided. Never a tile
 * with a preview: there is nothing to answer on it.
 */
export function ArtifactAsk({
  projectId,
  taskId,
  work,
  card,
  ...rest
}: {
  projectId: string
  taskId: string
  work?: BoardTask
  card: ArtifactAskCard
  'data-move'?: string
}) {
  const { open } = useArtifact(projectId, taskId, work)
  return <BoardCard {...card} onOpen={open} {...rest} />
}

/**
 * A permission no card of the board waits on, by its task: an artifact's chat set aside, or left in another lane, is still
 * an artifact, so its command stays off the board and its press opens its room; any other task's is `other`.
 */
export function StandaloneAsk({
  projectId,
  taskId,
  artifact,
  other,
  ...rest
}: {
  projectId: string
  taskId: string
  artifact: ArtifactAskCard
  other: ReactNode
  'data-move'?: string
}) {
  const { chat } = useArtifact(projectId, taskId)
  return chat?.artifact !== undefined ? <ArtifactAsk projectId={projectId} taskId={taskId} work={chat} card={artifact} {...rest} /> : other
}

export function ArtifactOnBoard({
  projectId,
  work,
  call = null,
  ...rest
}: {
  projectId: string
  work: BoardTask
  /** What its chat asks the person, while it waits on them. */
  call?: BoardCall | null
  'data-move'?: string
}) {
  const { client } = useServices()
  const cache = useQueryClient()
  const { latest, picture, open } = useArtifact(projectId, work.taskId, work)
  const problem = useFailed(call?.id)
  const asks = call !== null
  // Nothing drawn yet: the board's own card, said to be an artifact, and nothing on it moves.
  if (latest === undefined && !asks)
    return (
      <BoardCard
        status={TaskStatus.Running}
        word={artifactOnBoardText.drawing}
        artifact
        at={ago(work.startedAt ?? work.createdAt)}
        title={work.title}
        onOpen={open}
        {...rest}
      />
    )
  const choices = choicesOf(call)
  const answer = (value: string) => {
    if (call === null || choices === null) return
    failedTo(call.id, null)
    // At once: its call answered and its chat at work on it, in Running; the runtime's read follows.
    const key = keys.board(projectId)
    cache.setQueryData<BoardSnapshot>(key, (board) =>
      board === undefined
        ? board
        : {
            ...board,
            tasks: board.tasks.map((one) => (one.taskId === work.taskId ? { ...one, phase: 'running' } : one)),
            calls: board.calls.filter((one) => one.id !== call.id),
          },
    )
    void client.answerQuestion({ attentionId: call.id, answers: { [choices.field]: { values: [value] } } }).then(
      () => void cache.invalidateQueries({ queryKey: key }),
      (failure: unknown) => {
        failedTo(call.id, artifactOnBoardText.failed(messageOf(failure)))
        void cache.invalidateQueries({ queryKey: key })
      },
    )
  }
  const word = asks
    ? artifactOnBoardText.asks
    : latest === undefined
      ? artifactOnBoardText.drawing
      : artifactOnBoardText.drawingNext(latest.number + 1)
  return (
    <ArtifactTile
      title={latest?.title ?? work.title}
      asks={asks}
      word={word}
      picture={picture}
      {...(call === null
        ? {}
        : {
            // A question in words is answered in its chat, in the artifact's room; one that couldn't go says so over its choices.
            question:
              choices === null
                ? (call.question?.fields[0]?.question ?? call.title)
                : { text: problem === undefined ? choices.text : `${problem} ${choices.text}`, options: choices.options, onAnswer: answer },
          })}
      onOpen={open}
      {...rest}
    />
  )
}
