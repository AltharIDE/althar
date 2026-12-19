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
  // The look main numbered for the link last handed over, for looking again.
  const looking = useRef<number | null>(null)

  /** The task isn't on any home: its project's board is the way on, where the project is here. */
  const gone = (link: Extract<TaskLink, { kind: 'task' }>, unreached: boolean, unsearched: boolean) => {
    const none = (project: LinkProject | null) => {
      if (latest.current === link) setShown({ link, refusal: { kind: 'task-gone', board: project, unreached, unsearched } })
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
    looking.current = hunt?.hunt ?? null
    // What an earlier link said is let go at once, but this one's own, while it is looked for again; the task's thread is shown once the home has said where it is.
    setShown((now) => (now !== null && now.link === link && now.refusal.kind === 'task-gone' && now.refusal.looking === true ? now : null))
    if (link.kind === 'task-refused') return setShown({ link, refusal: { kind: 'task-unread' } })
    if (hunt?.nowhere === true) return gone(link, hunt.unreached, hunt.unsearched)
    // Not here, or this home couldn't say, or can't look a task up: the next home is asked, and the hunt keeps whether one couldn't.
    const missing = (unreached: boolean, unsearched: boolean) =>
      host.linkMissed === undefined || hunt === undefined
        ? gone(link, unreached || hunt?.unreached === true, unsearched || hunt?.unsearched === true)
        : host.linkMissed(hunt.hunt, link.task, link.project, hunt.tried, unreached || hunt.unreached, unsearched || hunt.unsearched)
    // A home of an older release has no such call: it is told apart from a task that isn't there, since it may be on that home.
    if (!reads(client).allows('GetTask')) return missing(false, true)
    void client.getTask({ taskId: link.task }).then(
      (task) => {
        if (latest.current !== link) return
        const open = () => {
          if (latest.current !== link) return
          setShown(null)
          void navigate({ to: '/threads/$threadId', params: { threadId: task.threadId } })
        }
        // Main brings the window forward only if this look is still the one it is making: a newer link may have taken over.
        if (hunt === undefined || host.linkFound === undefined) return open()
        void host.linkFound(hunt.hunt).then(
          (current) => current && open(),
          () => undefined,
        )
      },
      (error: unknown) => {
        if (latest.current !== link) return
        missing(!refusedAs(error, 'NotFound'), false)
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
      looking.current = null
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
      // A new look of the same number: main goes on with it from this computer's home again.
      follow(
        shown.link,
        looking.current === null ? undefined : { hunt: looking.current, tried: [], nowhere: false, unreached: false, unsearched: false },
      )
    },
  }
}
