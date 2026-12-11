import { type ReactNode, useEffect, useMemo } from 'react'

import type { ThreadItem, ThreadSnapshot } from '@althar/contracts'
import { asQuote } from '@althar/ui/composer'
import { ProjectMark } from '@althar/ui/foundations'
import type { ProjectRef } from '@althar/ui/home'
import { Button, Menu, MenuItem } from '@althar/ui/primitives'
import { TaskFace, Thread } from '@althar/ui/thread'

import { DraftComposer } from '../../shared/composer/DraftComposer'
import { draftKey, focusDraft } from '../../shared/composer/drafts'
import { NOTHING_HEARD } from '../../shared/items/heard'
import { LiveBlocks } from '../../shared/thread/LiveBlocks'
import { TaskAside } from '../task/TaskAside'
import s from './Home.module.css'
import type { OpenChat } from './useChats'

/*
 * A chat open in the home's middle. Started from the home's ask, it shows
 * from the press: the person's words, and a composer that keeps what they
 * write next until its thread is made. Then it is its conversation, drawn
 * as an aside is, with the composer every task has, what its lead says
 * signed by its lead; over the composer, its moves: Pin, Make it a task in
 * a project the person picks, which hands the chat to that project's
 * coordinator, and Archive. An archived chat has none: written to, it is
 * open again. Opened, its composer takes the focus, so what is typed goes to
 * it and Escape goes back home.
 */

export const chatOpenText = {
  placeholder: 'Reply',
  pin: 'Pin',
  unpin: 'Unpin',
  makeTask: 'Make it a task',
  archive: 'Archive',
}

/** What the coordinator is told, making a task of a chat: its title, and what the person said in it, quoted. */
export const taskOfChat = (title: string, said: ReadonlyArray<string>) =>
  [`Make a task of my chat “${title}”. What I said in it:`, ...said.map(asQuote)].join('\n\n')

/** What the person said in a chat's thread, in order. */
export const saidIn = (snapshot: ThreadSnapshot): ReadonlyArray<string> =>
  snapshot.items.flatMap((item) => (item.kind === 'user_message' && item.content.text.trim() !== '' ? [item.content.text] : []))

/** A project a chat can be made a task in. */
export interface ChatProject {
  readonly id: string
  readonly project: ProjectRef
}

export function ChatOpen({
  chat,
  projects,
  onBack,
  onOpenTask,
  onPin,
  onMakeTask,
  onArchive,
  notice,
}: {
  chat: OpenChat
  /** The projects it can be made a task in. */
  projects: ReadonlyArray<ChatProject>
  onBack: () => void
  /** Opens another task the conversation names, by its thread. */
  onOpenTask: (threadId: string) => void
  onPin: (pinned: boolean) => void
  /** Hands the chat to a project's coordinator, as a task to make, with what the person said in it. */
  onMakeTask: (projectId: string, said: ReadonlyArray<string>) => void
  onArchive: () => void
  /** Why the person's last move on a chat didn't go through, over the composer. */
  notice?: ReactNode
}) {
  // The composer the chat is written in: its thread's, or, while its thread is made, the one that keeps the words for it.
  const draft = chat.kind === 'starting' ? draftKey.chat(chat.taskId) : draftKey.task(chat.threadId)
  useEffect(() => focusDraft(draft), [draft])
  if (chat.kind === 'starting') return <StartingChat taskId={chat.taskId} title={chat.title} items={chat.items} />
  return (
    <TaskAside
      key={chat.threadId}
      threadId={chat.threadId}
      onBack={onBack}
      onOpenTask={onOpenTask}
      own
      notice={notice}
      bar={(snapshot) =>
        chat.archived || snapshot.task.phase === 'settled' ? null : (
          <ChatMoves
            pinned={chat.pinned}
            projects={projects}
            onPin={() => onPin(!chat.pinned)}
            onMakeTask={(projectId) => onMakeTask(projectId, saidIn(snapshot))}
            onArchive={onArchive}
          />
        )
      }
    />
  )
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

/** An open chat's moves, over its composer. */
function ChatMoves({
  pinned,
  projects,
  onPin,
  onMakeTask,
  onArchive,
}: {
  pinned: boolean
  projects: ReadonlyArray<ChatProject>
  onPin: () => void
  onMakeTask: (projectId: string) => void
  onArchive: () => void
}) {
  const t = chatOpenText
  return (
    <div className={s.moves}>
      <Button size="small" variant="quiet" icon={pinned ? 'unpin' : 'pin'} onClick={onPin}>
        {pinned ? t.unpin : t.pin}
      </Button>
      {projects.length > 0 && (
        <Menu
          label={t.makeTask}
          placement="above"
          align="start"
          trigger={
            <Button size="small" variant="quiet" icon="work" trailingIcon="chevronD">
              {t.makeTask}
            </Button>
          }
        >
          {projects.map(({ id, project }) => (
            <MenuItem key={id} lead={<ProjectMark seed={project.seed} ink={project.ink} size={16} />} onSelect={() => onMakeTask(id)}>
              {project.name}
            </MenuItem>
          ))}
        </Menu>
      )}
      <Button size="small" variant="quiet" icon="archive" onClick={onArchive}>
        {t.archive}
      </Button>
    </div>
  )
}
