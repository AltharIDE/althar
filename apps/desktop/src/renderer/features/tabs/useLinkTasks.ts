import { useQueryClient } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { useRef, useState } from 'react'

import { type LinkHunt, refusedAs, type TaskLink } from '@althar/contracts'
import type { LinkProject, LinkRefusal } from '@althar/ui/chrome'

import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { tabOf } from './tabs'

/*
 * A link that opens a task (althar://task), as main read it (main/windows/appLinks.ts). It holds the task's id and its
 * project's, nothing else, and it only opens: the window reads the task from the home it is on (`GetTask`) and goes to its
 * thread, as a notification does. A task this home hasn't, or couldn't say it has, is asked of the next home's window, main
 * passing the link on (`linkMissed`) without moving that window, until one has it, and the one that has it is brought
 * forward (`linkFound`); where none does, the window on this computer says why, with the project's board where the project
 * is here, and that a home couldn't be looked on, if one couldn't. Nothing is sent, started or changed.
 */

/** What the window says of a link it couldn't follow as it is: which link, and why. */
type Shown = { readonly link: TaskLink; readonly refusal: LinkRefusal }

/** A task link as the window follows it; `shown` is what it says of one it couldn't. */
export const useLinkTasks = () => {
  const { host, client } = useServices()
  const navigate = useNavigate()
  const cache = useQueryClient()
  const [shown, setShown] = useState<Shown | null>(null)
  // The link last handed over: what the window says is of it alone, an earlier one's answer coming too late to say.
  const latest = useRef<TaskLink | null>(null)

  /** The task isn't on any home: its project's board is the way on, where the project is here. */
  const gone = (link: Extract<TaskLink, { kind: 'task' }>, unreached: boolean) => {
    const none = (project: LinkProject | null) => {
      if (latest.current === link) setShown({ link, refusal: { kind: 'task-gone', board: project, unreached } })
    }
    if (link.project === null) return none(null)
    // The project, as the window knows it: found by its id on this home, and named from the projects the window holds.
    void Promise.all([client.findProjects({ named: link.project }), cache.fetchQuery(reads(client).projects())]).then(
      ([ids, held]) => {
        const only = ids.length === 1 ? held.projects.find((project) => project.id === ids[0]) : undefined
        none(only === undefined ? null : tabOf(only, 0))
      },
      () => none(null),
    )
  }

  const follow = (link: TaskLink, hunt?: LinkHunt) => {
    latest.current = link
    // What an earlier link said is let go at once, but this one's own, while it is looked for again; the task's thread is shown once the home has said where it is.
    setShown((now) => (now !== null && now.link === link && now.refusal.kind === 'task-gone' && now.refusal.looking === true ? now : null))
    if (link.kind === 'task-refused') return setShown({ link, refusal: { kind: 'task-unread' } })
    if (hunt?.nowhere === true) return gone(link, hunt.unreached)
    // Not here, or this home couldn't say: the next home is asked, and the hunt keeps whether one couldn't.
    const missing = (unreached: boolean) =>
      host.linkMissed === undefined
        ? gone(link, unreached)
        : host.linkMissed(link.task, link.project, hunt?.tried ?? [], unreached || hunt?.unreached === true)
    // A home of an older release has no such call: its task, if it has it, is for that home's window to open in its own release.
    if (!reads(client).allows('GetTask')) return missing(false)
    void client.getTask({ taskId: link.task }).then(
      (task) => {
        if (latest.current !== link) return
        setShown(null)
        // A window the link was passed on to isn't brought forward until it has the task.
        if (hunt !== undefined) host.linkFound?.()
        void navigate({ to: '/threads/$threadId', params: { threadId: task.threadId } })
      },
      (error: unknown) => {
        if (latest.current !== link) return
        missing(!refusedAs(error, 'NotFound'))
      },
    )
  }

  const refusal = shown === null ? null : shown.refusal
  return {
    follow,
    /** Why the last link wasn't followed, while it is said; null once it is closed. */
    refusal,
    close: () => {
      latest.current = null
      setShown(null)
    },
    /** The board of the project a link names, where its task isn't found. */
    openBoard: (projectId: string) => {
      setShown(null)
      void navigate({ to: '/projects/$projectId', params: { projectId } })
    },
    /** Looking again, where a home couldn't be looked on. */
    tryAgain: () => {
      if (shown === null || shown.refusal.kind !== 'task-gone' || shown.refusal.unreached !== true) return
      setShown({ link: shown.link, refusal: { ...shown.refusal, looking: true } })
      follow(shown.link)
    },
  }
}
