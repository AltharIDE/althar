import { type ReactNode, useEffect, useMemo } from 'react'

import type { ThreadItem, ThreadSnapshot } from '@althar/contracts'
import { asQuote } from '@althar/ui/composer'
import { TaskFace, Thread } from '@althar/ui/thread'

import { DraftComposer } from '../../shared/composer/DraftComposer'
import { draftKey, focusDraft } from '../../shared/composer/drafts'
import { NOTHING_HEARD } from '../../shared/items/heard'
import { LiveBlocks } from '../../shared/thread/LiveBlocks'
import { TaskAside } from '../task/TaskAside'
import type { OpenChat } from './useChats'

/*
 * A chat open in the home's middle, under its bar (the kit's ChatBar, which
 * HomeView fills: its title, Pin, Rename, Make it a task, Archive). Started
 * from the home's ask, it shows from the press: the person's words, and a
 * composer that keeps what they write next until its thread is made. Then it
 * is its conversation, drawn as an aside is, with the composer every task
 * has, what its lead says signed by its lead. Opened, its composer takes the
 * focus, so what is typed goes to it and Escape goes back home.
 */

export const chatOpenText = {
  placeholder: 'Reply',
}

/** What the coordinator is told, making a task of a chat: its title, and what the person said in it, quoted. */
export const taskOfChat = (title: string, said: ReadonlyArray<string>) =>
  [`Make a task of my chat “${title}”. What I said in it:`, ...said.map(asQuote)].join('\n\n')

/** What the person said in a chat's thread, in order. */
export const saidIn = (snapshot: ThreadSnapshot): ReadonlyArray<string> =>
  snapshot.items.flatMap((item) => (item.kind === 'user_message' && item.content.text.trim() !== '' ? [item.content.text] : []))

export function ChatOpen({
  chat,
  onBack,
  onOpenTask,
  notice,
}: {
  chat: OpenChat
  onBack: () => void
  /** Opens another task the conversation names, by its thread. */
  onOpenTask: (threadId: string) => void
  /** Why the person's last move on a chat didn't go through, over the composer. */
  notice?: ReactNode
}) {
  // The composer the chat is written in: its thread's, or, while its thread is made, the one that keeps the words for it.
  const draft = chat.kind === 'starting' ? draftKey.chat(chat.taskId) : draftKey.task(chat.threadId)
  useEffect(() => focusDraft(draft), [draft])
  if (chat.kind === 'starting') return <StartingChat taskId={chat.taskId} title={chat.title} items={chat.items} />
  return <TaskAside key={chat.threadId} threadId={chat.threadId} onBack={onBack} onOpenTask={onOpenTask} own notice={notice} />
}

/** A chat started from the home's ask, before its thread has its words: they show, and what is written next waits. */
function StartingChat({ taskId, title, items }: { taskId: string; title: string; items: ReadonlyArray<ThreadItem> }) {
  const source = useMemo(() => ({ items, turnRunning: false, worktree: null }), [items])
  return (
    <TaskFace
      composer={
        // Kept until its thread is made, then in the thread's own composer (useChats).
        <DraftComposer draft={draftKey.chat(taskId)} onSubmit={() => undefined} placeholder={chatOpenText.placeholder} />
      }
      under
    >
      <Thread label={title}>
        <LiveBlocks source={source} streaming={NOTHING_HEARD} outputs={NOTHING_HEARD} ticking={false} threadId={taskId} />
      </Thread>
    </TaskFace>
  )
}
