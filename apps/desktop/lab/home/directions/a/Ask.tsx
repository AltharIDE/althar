import { useState } from 'react'

import type { HomeProps } from '@althar/ui/screens'

import { useNow, MINUTE } from '../../../../src/renderer/shared/words/time'
import { chatStore, useChats } from '../chats/engine'
import { ChatComposer, ChatList, ChatMoves, ChatPane, Frame, movedWords, Needs } from '../Frame'
import s from './Ask.module.css'

/*
 * A · Ask: the chat path, taken plainly. The home's middle opens on a composer: whatever is asked runs on This Mac,
 * in a chat that belongs to no project. What needs you sits under it, as today. The chats are beside the projects, as
 * places of their own, the latest first, until a week passes with nothing said in one, when it clears itself. One
 * open takes the middle: the real conversation, its composer, and over it Make it a task (into a project) and Clear.
 */

export function Ask({ props }: { props: HomeProps }) {
  useChats()
  const now = useNow(true, MINUTE)
  const [open, setOpen] = useState<string | null>(null)
  const [moved, setMoved] = useState<string | null>(null)
  const chats = chatStore.open()
  const chat = open === null ? undefined : chatStore.get(open)
  const projects = props.projects.map((one) => one.project)

  const side = <ChatList chats={chats} open={open} now={now} onOpen={setOpen} onNew={() => setOpen(null)} moved={moved} />

  return (
    <Frame props={props} side={side}>
      {chat !== undefined ? (
        <div className={s.open}>
          <ChatPane
            threadId={chat.threadId}
            onBack={() => setOpen(null)}
            bar={
              <ChatMoves
                projects={projects}
                onTask={(project) => {
                  chatStore.move(chat.threadId, project.name)
                  setMoved(movedWords(chat.title, project.name))
                  setOpen(null)
                }}
                onClear={() => {
                  chatStore.clear(chat.threadId)
                  setOpen(null)
                }}
              />
            }
          />
        </div>
      ) : (
        <>
          <div className={s.ask}>
            <ChatComposer
              className={s.composer}
              onSend={(text) => setOpen(chatStore.start(text).threadId)}
              suggestion="Look around this Mac and see what space we can free up"
            />
          </div>
          <Needs needs={props.needs ?? []} />
        </>
      )}
    </Frame>
  )
}
