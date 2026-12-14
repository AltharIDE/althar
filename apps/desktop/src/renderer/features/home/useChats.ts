import { useQuery } from '@tanstack/react-query'
import { useLayoutEffect, useMemo, useRef, useState } from 'react'

import type { BoardTask, PlanStep, ThreadItem, ThreadSnapshot } from '@althar/contracts'
import type { ChatListItem } from '@althar/ui/home'

import { canCall, messageOf, newTaskId } from '../../data/client'
import { usePress } from '../../data/press'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { draftKey, draftOf, draftSent, setDraftText } from '../../shared/composer/drafts'
import { sayToCoordinator } from '../../shared/composer/openCoordinator'
import { releaseSending, sending, withQueued } from '../../shared/items/items'
import { asideTitle } from '../../shared/tasks/asideTitle'
import { ago } from '../../shared/words/time'
import { saidInChat, taskOfChat } from './handOff'

/*
 * The person's chats on this computer, on no project (docs/decisions/tasks.md,
 * "Asides"): the tasks on Scratch of the place the home keeps for them
 * (`Machine.chats`), read from its board. Those pinned come first, the one
 * pinned last at the top, then the rest, the latest first; those archived,
 * by the person or after a quiet week, are apart. Pinning, unpinning,
 * renaming and archiving show at once, the runtime catching up behind, and
 * one it refuses comes back with a line saying why. A chat started from the home's ask shows
 * from the press, in the list after the pinned and open in the middle with
 * the person's words, while its task is made and its words go to it; it is
 * its own conversation once its thread has them. Made a task, a chat goes
 * to the project's coordinator as a message, with everything the person said
 * in it, and the person with it. It shows among the archived at once, and
 * is put away only once the coordinator has taken it; where it hasn't, it
 * is back as it was, with a line saying why.
 */

export const chatsText = {
  untitled: 'New chat',
  pinFailed: (title: string, why: string) => `Couldn’t pin ${title}. ${why}`,
  unpinFailed: (title: string, why: string) => `Couldn’t unpin ${title}. ${why}`,
  renameFailed: (title: string, why: string) => `Couldn’t rename ${title}. ${why}`,
  archiveFailed: (title: string, why: string) => `Couldn’t archive ${title}. ${why}`,
  startFailed: (why: string) => `Couldn’t start the chat. ${why}`,
  handOffFailed: (title: string, project: string, why: string) => `Couldn’t hand ${title} to ${project}. ${why}`,
  nothingSaid: 'Nothing you said in it was found to hand over.',
  notTaken: 'Its coordinator didn’t take the message.',
  notReached: 'The message didn’t reach its coordinator.',
}

/** Why a chat wasn't handed over, in its words: nothing of the person's in it, or the coordinator didn't take it. */
class NotHandedOver extends Error {}

/** How long an archive the runtime took waits for the board to say so, before the board is believed again. */
const BELIEVED = 10_000

const NO_PINS: ReadonlyArray<string> = []
const NO_TASKS: ReadonlyArray<BoardTask> = []

/** A chat started here, while its task is made and its first words go: what shows of it meanwhile. */
interface Starting {
  readonly title: string
  readonly words: string
  readonly items: ReadonlyArray<ThreadItem>
  readonly at: string
  /** Its thread, once it has the words. */
  readonly threadId: string | null
}

/** The chat open in the home's middle: one starting, shown from the press, or a chat with its thread. */
export type OpenChat =
  | { readonly kind: 'starting'; readonly taskId: string; readonly title: string; readonly items: ReadonlyArray<ThreadItem> }
  | {
      readonly kind: 'chat'
      readonly taskId: string
      readonly threadId: string
      readonly title: string
      readonly pinned: boolean
      readonly archived: boolean
    }

/** A chat's title as its row and its moves say it, in quotes, or the chat where it has none. */
const quoted = (title: string) => (title === '' ? 'the chat' : `“${title}”`)

/** When a chat was last said to, or made, the latest first. */
const lastAt = (task: BoardTask) => task.latest?.at ?? task.createdAt

/** The chats in the place's board, as the person's moves leave them, and the chat open, by its task. */
export function useChats({
  place,
  open,
  onOpen,
  onBack,
}: {
  /** The place the home keeps the person's chats in; null where this home has none. */
  place: string | null
  /** The chat open in the middle, by its task: the home route's `chat`. */
  open: string | undefined
  /** Opens a chat in the middle, by its task. */
  onOpen: (taskId: string) => void
  /** Back to the home, from a chat that went. */
  onBack: () => void
}) {
  const { client, cache } = useServices()
  const read = reads(client)
  const boardRead = useQuery({ ...read.board(place ?? ''), enabled: place !== null }).data ?? null
  const board = place === null ? null : boardRead
  const pinsRead = useQuery({ ...read.pins(place ?? ''), enabled: place !== null && canCall(client, 'GetPins') }).data ?? NO_PINS
  // Pins and unpins made here, each until the pins are read again after its answer, by its place among the presses.
  const [pinning, setPinning] = useState<ReadonlyMap<string, { readonly pinned: boolean; readonly at: number }>>(new Map())
  // Chats archived here, until the board says so.
  const [archiving, setArchiving] = useState<ReadonlySet<string>>(new Set())
  // Chats being made tasks here, shown among the archived until they are archived, or back where they weren't handed over.
  const [handing, setHanding] = useState<ReadonlySet<string>>(new Set())
  // Chats renamed here, by their new titles, until the board has them.
  const [renamed, setRenamed] = useState<ReadonlyMap<string, string>>(new Map())
  const [starting, setStarting] = useState<ReadonlyMap<string, Starting>>(new Map())
  const [failed, setFailed] = useState<string | null>(null)
  // Why the last chat started here didn't: over the ask's composer, where its words are back.
  const [startFailed, setStartFailed] = useState<string | null>(null)
  const press = usePress()
  // What is open now, for an answer that comes after the person moved on.
  const openNow = useRef(open)
  useLayoutEffect(() => {
    openNow.current = open
  })

  const tasks = board?.tasks ?? NO_TASKS
  const chats = useMemo(() => tasks.filter((task) => task.scratch === true), [tasks])

  // An archive the board says is one again: its task settled.
  const agreed = [...archiving].filter((taskId) => chats.find((task) => task.taskId === taskId)?.phase === 'settled')
  if (agreed.length > 0) setArchiving((now) => new Set([...now].filter((taskId) => !agreed.includes(taskId))))
  // A rename the board has too.
  const named = [...renamed].filter(([taskId, title]) => chats.find((task) => task.taskId === taskId)?.title === title)
  if (named.length > 0) setRenamed((now) => new Map([...now].filter(([taskId]) => !named.some(([id]) => id === taskId))))
  // A chat started here is the board's once its thread has the words and the board has them too.
  const arrived = [...starting].filter(
    ([taskId, one]) => one.threadId !== null && chats.some((task) => task.taskId === taskId && task.unsaid !== true),
  )
  if (arrived.length > 0) setStarting((now) => new Map([...now].filter(([taskId]) => !arrived.some(([id]) => id === taskId))))

  const pins = useMemo(() => {
    const ours = [...pinning]
      .filter(([, one]) => one.pinned)
      .sort(([, a], [, b]) => b.at - a.at)
      .map(([taskId]) => taskId)
    return [...ours, ...pinsRead.filter((taskId) => !pinning.has(taskId))]
  }, [pinsRead, pinning])

  const settled = (task: BoardTask) => task.phase === 'settled' || archiving.has(task.taskId) || handing.has(task.taskId)
  /** A chat's title, as renamed here or as the board has it. */
  const titled = (task: BoardTask) => renamed.get(task.taskId) ?? task.title

  const listed = (now: Date) => {
    const rowOf = (task: BoardTask, pinned: boolean): ChatListItem => ({
      id: task.taskId,
      title: titled(task) === '' ? chatsText.untitled : titled(task),
      when: ago(lastAt(task), now),
      ...(pinned ? { pinned: true } : {}),
      ...(task.phase === 'waiting' ? { waiting: true } : task.phase === 'running' && task.unsaid !== true ? { live: true } : {}),
    })
    const shown = chats.filter((task) => !starting.has(task.taskId) && !settled(task) && (task.unsaid !== true || task.taskId === open))
    const pinned = pins.flatMap((taskId) => shown.filter((task) => task.taskId === taskId))
    const rest = shown.filter((task) => !pins.includes(task.taskId)).sort((a, b) => (lastAt(a) < lastAt(b) ? 1 : -1))
    const started = [...starting]
      .sort(([, a], [, b]) => (a.at < b.at ? 1 : -1))
      .map(([taskId, one]): ChatListItem => ({ id: taskId, title: one.title, when: ago(one.at, now), live: true }))
    const archived = chats
      .filter(settled)
      .sort((a, b) => (archiving.has(a.taskId) ? -1 : archiving.has(b.taskId) ? 1 : (a.settledAt ?? '') < (b.settledAt ?? '') ? 1 : -1))
      .map((task) => rowOf(task, false))
    return {
      chats: [...pinned.map((task) => rowOf(task, true)), ...started, ...rest.map((task) => rowOf(task, false))],
      archived,
    }
  }

  /** The chat open, by its task: one starting, as the board has it, or as a thread of it the window has read. */
  const opened = ((): OpenChat | null => {
    if (open === undefined) return null
    const own = starting.get(open)
    if (own !== undefined && own.threadId === null) return { kind: 'starting', taskId: open, title: own.title, items: own.items }
    const task = chats.find((one) => one.taskId === open)
    const threadId =
      own?.threadId ??
      task?.threadId ??
      cache.getQueriesData<ThreadSnapshot>({ queryKey: ['thread'] }).find(([, thread]) => thread?.task.id === open)?.[1]?.threadId ??
      null
    if (threadId === null) return null
    return {
      kind: 'chat',
      taskId: open,
      threadId,
      title: renamed.get(open) ?? own?.title ?? (task === undefined ? '' : titled(task)),
      pinned: pins.includes(open),
      archived: task !== undefined && settled(task),
    }
  })()

  const titleOf = (taskId: string) => {
    const task = chats.find((one) => one.taskId === taskId)
    return quoted(renamed.get(taskId) ?? starting.get(taskId)?.title ?? (task === undefined ? '' : task.title))
  }

  /** Pins a chat, or takes its pin off: at once, taken back where the runtime refuses. */
  const pin = (taskId: string, pinned: boolean) => {
    if (place === null) return
    setFailed(null)
    const title = titleOf(taskId)
    const drop = (at: number) =>
      setPinning((now) => {
        if (now.get(taskId)?.at !== at) return now
        const next = new Map(now)
        next.delete(taskId)
        return next
      })
    void press({
      show: (at) => setPinning((now) => new Map([...now, [taskId, { pinned, at }] as const])),
      send: () => client.pinTask({ taskId, pinned }),
      // The pins as the runtime has them now, then the press's own no more.
      kept: (_, at) =>
        void cache
          .fetchQuery({ ...read.pins(place), staleTime: 0 })
          .catch(() => undefined)
          .then(() => drop(at)),
      back: (error, at) => {
        drop(at)
        setFailed((pinned ? chatsText.pinFailed : chatsText.unpinFailed)(title, messageOf(error)))
      },
    })
  }

  /** Renames a chat: at once, in its row and its bar, taken back where the runtime refuses. */
  const rename = (taskId: string, title: string) => {
    // One not made yet has no task to rename.
    if (place === null || !chats.some((task) => task.taskId === taskId)) return
    setFailed(null)
    const was = titleOf(taskId)
    const drop = () =>
      setRenamed((now) => {
        if (now.get(taskId) !== title) return now
        const next = new Map(now)
        next.delete(taskId)
        return next
      })
    void press({
      show: () => setRenamed((now) => new Map([...now, [taskId, title]])),
      send: () => client.renameTask({ taskId, title }),
      kept: () => void cache.invalidateQueries({ queryKey: keys.board(place) }),
      back: (error) => {
        drop()
        setFailed(chatsText.renameFailed(was, messageOf(error)))
      },
    })
  }

  /** Archives a chat: at once, taken back where the runtime refuses; the one open goes back to the home. */
  const archive = (taskId: string, then?: () => void) => {
    // One not made yet has nothing to archive.
    if (!chats.some((task) => task.taskId === taskId)) return
    setFailed(null)
    const title = titleOf(taskId)
    const drop = () =>
      setArchiving((now) => {
        if (!now.has(taskId)) return now
        const next = new Set(now)
        next.delete(taskId)
        return next
      })
    void press({
      show: () => {
        setArchiving((now) => new Set([...now, taskId]))
        if (then !== undefined) then()
        else if (openNow.current === taskId) onBack()
      },
      send: () => client.markTaskDone({ taskId }),
      kept: () => void setTimeout(drop, BELIEVED),
      back: (error) => {
        drop()
        setFailed(chatsText.archiveFailed(title, messageOf(error)))
      },
    })
  }

  /**
   * Makes a chat a task in a project: the person goes to its conversation at once (`go`), and the coordinator is told, with
   * all the person said in the chat, read from its thread; the chat is put away once the coordinator took it, and stays,
   * with why, where it didn't.
   */
  const makeTask = (taskId: string, project: { readonly id: string; readonly name: string }, go: () => void) => {
    const chat = chats.find((task) => task.taskId === taskId)
    const threadId = chat?.threadId ?? null
    if (chat === undefined || threadId === null) return
    setFailed(null)
    const title = titled(chat)
    const drop = () =>
      setHanding((now) => {
        if (!now.has(taskId)) return now
        const next = new Set(now)
        next.delete(taskId)
        return next
      })
    void press({
      show: () => {
        setHanding((now) => new Set([...now, taskId]))
        go()
      },
      send: async () => {
        const said = await saidInChat(client, threadId)
        if (said.length === 0) throw new NotHandedOver(chatsText.nothingSaid)
        const answered = await sayToCoordinator(project.id, taskOfChat(title, said))
        if (answered === 'refused') throw new NotHandedOver(chatsText.notTaken)
        // Its project left, or its conversation not read, before it was said: never said later, and the chat stays.
        if (answered === 'unclaimed') throw new NotHandedOver(chatsText.notReached)
      },
      kept: () => {
        archive(taskId)
        drop()
      },
      back: (error) => {
        drop()
        setFailed(chatsText.handOffFailed(quoted(title), project.name, error instanceof NotHandedOver ? error.message : messageOf(error)))
      },
    })
  }

  /**
   * A chat on no project, from the home's ask: open at once with the person's words, while its task is made, on `lead`, and the
   * words go to its thread. Where it didn't start, the home is back, the words in its composer, and a line says why.
   */
  const start = (body: string, lead: PlanStep) => {
    const words = body.trim()
    if (place === null || words === '') return
    const taskId = newTaskId()
    const title = asideTitle(words)
    const optimistic = sending([], { text: words, queued: false, interrupting: false })
    void press({
      show: () => {
        setStarting(
          (now) => new Map([...now, [taskId, { title, words, items: optimistic.items, at: new Date().toISOString(), threadId: null }]]),
        )
        onOpen(taskId)
        draftSent(draftKey.home)
        setStartFailed(null)
      },
      send: async () => {
        const started = await client.startTask({ projectId: place, title, steps: [lead], chat: true, taskId })
        await client.send({ threadId: started.threadId, body: words, disposition: 'after_current' })
        // Its thread, read with the words: the chat opens on them, without a skeleton between.
        await cache.fetchQuery({ ...read.thread(started.threadId), staleTime: 0 }).catch(() => undefined)
        return started.threadId
      },
      kept: (threadId) => {
        releaseSending(optimistic.id)
        // What the person wrote meanwhile goes on in the thread's own composer.
        const written = draftOf(draftKey.chat(taskId)).text
        if (written !== '') {
          setDraftText(draftKey.task(threadId), (now) => withQueued(now, written))
          draftSent(draftKey.chat(taskId))
        }
        setStarting((now) => {
          const one = now.get(taskId)
          return one === undefined ? now : new Map([...now, [taskId, { ...one, threadId }]])
        })
        void cache.invalidateQueries({ queryKey: keys.board(place) })
      },
      back: (error) => {
        releaseSending(optimistic.id)
        setStarting((now) => {
          const next = new Map(now)
          next.delete(taskId)
          return next
        })
        setDraftText(draftKey.home, (now) => withQueued(now, words))
        setStartFailed(chatsText.startFailed(messageOf(error)))
        if (openNow.current === taskId) onBack()
      },
    })
  }

  return {
    /** The rows of the list, as of `now`: the chats, and those archived. */
    listed,
    open: opened,
    /** The pins as the person's presses left them, the one pinned last first. */
    pins,
    pin,
    rename,
    archive,
    makeTask,
    start,
    /** Why the person's last move on a chat didn't go through; null for none. */
    failed,
    dismiss: () => setFailed(null),
    /** Why the last chat started here didn't start; null for none. */
    startFailed,
    dismissStart: () => setStartFailed(null),
  }
}

export type ChatsModel = ReturnType<typeof useChats>
