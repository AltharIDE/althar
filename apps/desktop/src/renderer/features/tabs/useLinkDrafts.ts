import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { useEffect, useEffectEvent, useRef, useState } from 'react'

import { DRAFT_LINK_TEXT, type DraftLink } from '@althar/contracts'
import type { LinkProject, LinkRefusal } from '@althar/ui/chrome'
import { Room } from '@althar/ui/foundations'

import { messageOf } from '../../data/client'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { addToDraft, draftKey, draftOf, focusDraft } from '../../shared/composer/drafts'
import { openCoordinator } from '../../shared/composer/openCoordinator'
import { tabOf } from './tabs'

/*
 * A link that opens Althar on a project with a task drafted (althar://new),
 * as main read it (main/windows/appLinks.ts). Its project is found by the
 * home (FindProjects: its id, or a repository of it), and its words go under
 * what the project's composer holds, a blank line between, never over it,
 * and once where the same link is opened again; the project opens on its
 * coordinator's conversation, over any aside, with the composer taking the
 * focus, and nothing is sent: the person reads it and sends it, or doesn't.
 * A link whose project isn't here, or is several, or that says too much or
 * starts with a command, is said over the window instead, with the way on
 * where there is one.
 */

/** A link's task, as it waits for its project. */
type Drafted = Extract<DraftLink, { kind: 'draft' }>

/** What the window says of a link it couldn't follow as it is: which link, and why. */
type Shown =
  | { readonly kind: 'refused'; readonly link: Drafted | null; readonly refusal: LinkRefusal }
  /** Several projects have its repository: their ids, newest first, named as the window knows them as it draws. */
  | { readonly kind: 'several'; readonly link: Drafted; readonly ids: ReadonlyArray<string> }

/** Why main couldn't read a link, as the window says it. */
const refusalOf = (why: Extract<DraftLink, { kind: 'refused' }>['why']): LinkRefusal =>
  why === 'too-long' ? { kind: 'too-long', most: DRAFT_LINK_TEXT } : { kind: why }

/** Links that draft a task, as the window follows them; `newProject` is New project, for a link to a project Althar hasn't. */
export const useLinkDrafts = (newProject: () => void) => {
  const { host, client } = useServices()
  const navigate = useNavigate()
  const projects = useQuery(reads(client).projects()).data?.projects ?? null
  const [shown, setShown] = useState<Shown | null>(null)
  // The link last handed over: what the window says is of it alone, an earlier one's refusal coming too late to say.
  const latest = useRef<DraftLink | null>(null)
  // Links whose dialog the person closed, as Althar looked again: what it then finds is neither drafted nor said.
  const closed = useRef(new WeakSet<DraftLink>())

  /** The words under the project's composer's, the project open on its coordinator's conversation, and the composer taking the focus. */
  const draftIn = (projectId: string, text: string) => {
    const key = draftKey.coordinator(projectId)
    // The same link opened again, as a browser may hand it twice, drafts its words once.
    const now = draftOf(key).text.trimEnd()
    if (text !== '' && now !== text && !now.endsWith(`\n\n${text}`)) addToDraft(key, text)
    focusDraft(key)
    // Its own conversation shows, over any aside open there, as Run's Ask brings it.
    openCoordinator(projectId)
    void navigate({ to: '/projects/$projectId', params: { projectId }, search: { room: Room.Talk } })
  }

  const follow = (link: DraftLink) => {
    latest.current = link
    if (link.kind === 'refused') {
      setShown({ kind: 'refused', link: null, refusal: refusalOf(link.why) })
      return
    }
    void client.findProjects({ named: link.project }).then(
      (ids) => {
        if (closed.current.has(link)) return
        // Its project found, its task is drafted, though another link came meanwhile; what's said is the last link's alone.
        const [only] = ids
        if (ids.length === 1 && only !== undefined) {
          if (latest.current === link) setShown(null)
          draftIn(only, link.text)
          return
        }
        if (latest.current !== link) return
        if (ids.length === 0) setShown({ kind: 'refused', link, refusal: { kind: 'unknown', project: link.project } })
        else setShown({ kind: 'several', link, ids })
      },
      (error: unknown) => {
        if (latest.current === link && !closed.current.has(link))
          setShown({ kind: 'refused', link, refusal: { kind: 'failed', why: messageOf(error) } })
      },
    )
  }

  const followed = useEffectEvent(follow)
  useEffect(() => host.onDraftLink?.(followed), [host])

  const byId = new Map((projects ?? []).map((project) => [project.id, project]))
  const refusal: LinkRefusal | null =
    shown === null
      ? null
      : shown.kind === 'refused'
        ? shown.refusal
        : {
            kind: 'several',
            project: shown.link.project,
            projects: shown.ids.flatMap((id): ReadonlyArray<LinkProject> => {
              const project = byId.get(id)
              return project === undefined ? [] : [tabOf(project, 0)]
            }),
          }

  return {
    /** Why the last link wasn't followed, while it is said; null once it is closed, or where it was. */
    refusal,
    /** Closed, its link forgotten; a newer link's refusal, still to come, is said. */
    close: () => {
      if (shown !== null && shown.link !== null) closed.current.add(shown.link)
      setShown(null)
    },
    /** One of the projects a link names: its task is drafted there. */
    draftIn: (projectId: string) => {
      setShown(null)
      if (shown !== null && shown.link !== null) draftIn(projectId, shown.link.text)
    },
    /** New project, for a link to one Althar hasn't, which the person opens again once it's made. */
    newProject: () => {
      setShown(null)
      newProject()
    },
    /** Looking for its project again, where Althar couldn't, the dialog saying so until it is found or not. */
    tryAgain: () => {
      if (shown === null || shown.kind !== 'refused' || shown.refusal.kind !== 'failed' || shown.link === null) return
      setShown({ ...shown, refusal: { ...shown.refusal, looking: true } })
      follow(shown.link)
    },
  }
}
