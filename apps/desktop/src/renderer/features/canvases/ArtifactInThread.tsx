import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { createContext, useContext } from 'react'

import type { BoardTask, CanvasSummary } from '@althar/contracts'
import { Room } from '@althar/ui/foundations'
import { ArtifactPicture, useThreadShell } from '@althar/ui/thread'

import { pictureUrl } from '../../../main/places/pictureAddress'
import { reads } from '../../data/reads'
import { useStoredBoard } from '../../data/boards'
import { useServices } from '../../data/Services'
import type { ArtifactContent } from '../../shared/thread/thread'
import { artifactKind } from '../../shared/files/shown'
import { ago } from '../../shared/words/time'
import { askToOpen } from './opening'

/*
 * An artifact in the thread that started it (ADR-104), read live: its chat
 * from the project's board (at work, or asking, while it is open), its canvas
 * from the project's canvases, and a picture of its latest version as the
 * Artifacts view keeps one. Beside opens it beside the conversation; Open
 * takes the person to it in its room. The newest of its items in the thread
 * shows it; the earlier fold to a line.
 */

/** Each artifact's newest item in the thread, by its chat's task: the others fold. */
export const NewestArtifacts = createContext<ReadonlyMap<string, string>>(new Map())

/** The newest item of each artifact among `items`, in their order. */
export const newestArtifacts = (items: ReadonlyArray<{ readonly id: string; readonly artifact: ArtifactContent }>) =>
  new Map(items.map((one) => [one.artifact.taskId, one.id] as const))

/** Its canvas among the project's: the one its chat is about, or that its chat last published. */
export const canvasOf = (canvases: ReadonlyArray<CanvasSummary>, taskId: string, chat: BoardTask | undefined) =>
  canvases.find(
    (one) =>
      one.chat?.taskId === taskId ||
      (chat?.artifact?.canvasId != null && one.id === chat.artifact.canvasId) ||
      (one.latest.by.role === 'chat' && one.latest.by.taskId === taskId),
  )

/**
 * An artifact by its chat, read live: its chat on the project's board (given, where the caller has it), its canvas among the
 * project's, a picture of its latest version as the Artifacts view keeps one, and the way to it in its room.
 */
export const useArtifact = (projectId: string, taskId: string, given?: BoardTask) => {
  const { client, host } = useServices()
  const navigate = useNavigate()
  const { board } = useStoredBoard(given === undefined ? projectId : null)
  const canvases = useQuery(reads(client).canvases(projectId))
  const chat = given ?? board?.tasks.find((one) => one.taskId === taskId)
  const summary = canvasOf(canvases.data ?? [], taskId, chat)
  const latest = summary?.latest
  const drawn = latest !== undefined && (latest.kind === 'html' || latest.kind === 'boards')
  const kept = useQuery({
    queryKey: ['canvasPicture', latest?.manifest ?? ''] as const,
    queryFn: async () => (latest === undefined ? null : ((await host.canvases?.picture?.(latest.manifest)) ?? null)),
    enabled: drawn && host.canvases?.picture !== undefined,
    // A version's picture, once kept, never changes; one not kept yet is asked for again as it comes back.
    staleTime: (query: { state: { data: unknown } }) => (query.state.data === null ? 0 : Number.POSITIVE_INFINITY),
  })
  const picture = latest !== undefined && artifactKind(latest) === 'picture' ? pictureUrl(latest.entrySha256, true) : (kept.data ?? null)
  const open = () => {
    // Drawing its first version, it opens by its chat's task; once drawn, as its canvas.
    askToOpen(projectId, summary?.id ?? taskId)
    void navigate({ to: '/projects/$projectId', params: { projectId }, search: { room: Room.Artifacts } })
  }
  return { chat, summary, latest, picture, open }
}

export function ArtifactInThread({ id, artifact }: { id: string; artifact: ArtifactContent }) {
  const shell = useThreadShell()
  const newest = useContext(NewestArtifacts).get(artifact.taskId)
  const { chat, summary, latest, picture, open } = useArtifact(artifact.projectId, artifact.taskId)
  const beside =
    summary === undefined || latest === undefined || shell.openCanvas === undefined
      ? undefined
      : () =>
          shell.openCanvas?.({ canvasId: summary.id, name: summary.name, title: latest.title, kind: artifactKind(latest), version: null })
  const folded = newest !== undefined && newest !== id
  // The item posted as it started stood for its first version: folded, it says that one, with the later below.
  const shownVersion = folded ? (artifact.version ?? 1) : (latest?.number ?? null)
  // Asking or at work, as its chat is on the board; stopped, finished or gone, it stands still, saying it isn't drawn.
  const asks = chat?.phase === 'waiting'
  const drawing = chat !== undefined && (chat.phase === 'running' || chat.phase === 'planned' || chat.phase === 'drafting')
  return (
    <div data-item={id}>
      <ArtifactPicture
        title={latest?.title ?? artifact.title}
        version={shownVersion}
        drawing={drawing}
        asks={asks}
        {...(latest === undefined ? {} : { when: ago(latest.at), kind: artifactKind(latest), note: latest.note })}
        picture={picture}
        {...(artifact.version === null || folded ? {} : { arrived: artifact.version })}
        {...(folded && latest !== undefined ? { folded: { latest: latest.number } } : {})}
        {...(beside === undefined ? {} : { onBeside: beside })}
        onOpen={open}
      />
    </div>
  )
}
