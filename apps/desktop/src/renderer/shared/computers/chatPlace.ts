import { useQuery } from '@tanstack/react-query'

import { ProjectInk } from '@althar/ui/foundations'
import type { ProjectRef } from '@althar/ui/home'

import { canCall } from '../../data/client'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { useHomeName } from '../words/homeName'

/*
 * Where the person's chats with no project go on the home's computer (`Machine.chats`): a place of that computer's own, which
 * the list of projects leaves out. Named as the window names the home, This Mac or the other computer's name, and drawn, where
 * what waits in one of its chats is listed among the projects' (Needs you, the edge), with a mark of its own as a project is.
 * None on a home that isn't the person's own computer, nor on an older one.
 */

export interface ChatPlace {
  readonly projectId: string
  /** The computer, as the window names it: This Mac, or the other computer's name. */
  readonly computer: string
  /** The place, where its chats' calls are listed among the projects'. */
  readonly ref: ProjectRef
}

export const useChatPlace = (): ChatPlace | null => {
  const { client } = useServices()
  const { title } = useHomeName()
  const chats = useQuery({ ...reads(client).machine(), enabled: canCall(client, 'GetMachine') }).data?.chats
  if (chats === undefined) return null
  return { projectId: chats.projectId, computer: title, ref: { seed: chats.projectId, ink: ProjectInk.Slate, name: title } }
}

/** The place among the projects a call is listed under: none where the home keeps no chats. */
export const placeRefs = (place: ChatPlace | null): ReadonlyMap<string, ProjectRef> =>
  place === null ? new Map() : new Map([[place.projectId, place.ref]])

/**
 * Whether the person has a chat with no project on this computer, open or put away, as the place's board was read: the home is
 * theirs then, with no project as with some, so their chats stay a press away and they can ask a new one.
 */
export const useChatsKept = (): boolean => {
  const { client } = useServices()
  const place = useChatPlace()?.projectId
  const board = useQuery({ ...reads(client).board(place ?? ''), enabled: place !== undefined }).data
  return place !== undefined && board !== undefined && chatsIn(board.tasks)
}

/** Whether a board's tasks hold a chat the person said something in. */
export const chatsIn = (tasks: ReadonlyArray<{ readonly scratch?: boolean | undefined; readonly unsaid?: boolean | undefined }>) =>
  tasks.some((task) => task.scratch === true && task.unsaid !== true)
