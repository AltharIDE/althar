import { useState } from 'react'

import { Heading, IconButton } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { useNow, MINUTE } from '../../../../src/renderer/shared/words/time'
import { chatStore, KEEP_DAYS, useChats } from '../chats/engine'
import { ChatComposer, ChatMoves, ChatPane, ChatRow, Frame, movedWords, Needs } from '../Frame'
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

  const side = (
    <section className={s.chats} aria-labelledby="lab-chats">
      <div className={s.chatsHead}>
        <Heading level={2} id="lab-chats" className={s.chatsTitle}>
          Chats
        </Heading>
        <IconButton icon="plus" size="small" label="New chat" onClick={() => setOpen(null)} />
      </div>
      <div className={s.rows}>
        {chats.map((one) => (
          <ChatRow key={one.threadId} chat={one} now={now} current={one.threadId === open} onOpen={() => setOpen(one.threadId)} />
        ))}
      </div>
      {moved !== null && <p className={s.moved}>{moved}</p>}
      <p className={s.foot}>A chat clears itself after {KEEP_DAYS} days of quiet.</p>
    </section>
  )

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
