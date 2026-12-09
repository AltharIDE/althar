import { type ComponentType, useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import type { HomeProps } from '@althar/ui/screens'
import { AsideTabs } from '@althar/ui/thread'

import { ago, MINUTE, useNow } from '../../../../src/renderer/shared/words/time'
import { chatStore, useChats } from '../chats/engine'
import { ChatComposer, ChatMoves, ChatPane, Frame } from '../Frame'
import s from './Scratch.module.css'

/*
 * B · Scratch: what a project's conversation already has, given to the home. Over the home's middle, the asides bar:
 * Home first, then each chat on This Mac as a pill, the latest first, a still dot while its agent is at it, an × that
 * throws it away, and + for a new one. The home itself is today's, unchanged; a chat open takes its middle, the projects
 * staying beside it. Nothing else is new: no list of chats, no page of them. Older ones go under the bar's search.
 */

const NEW = 'new'

export function Scratch({ props, Real }: { props: HomeProps; Real: ComponentType<HomeProps> }) {
  useChats()
  const now = useNow(true, MINUTE)
  const [open, setOpen] = useState<string | null>(null)
  const chats = chatStore.open()
  const chat = open === null || open === NEW ? undefined : chatStore.get(open)
  const projects = props.projects.map((one) => one.project)
  const asides = [
    ...(open === NEW ? [{ id: NEW, title: '' }] : []),
    ...chats.map((one) => ({
      id: one.threadId,
      title: one.title,
      running: one.running,
      ago: ago(one.latestAt, new Date(now)),
    })),
  ]
  const bar = (
    <AsideTabs
      className={s.bar}
      mark={<Icon name="house" size={14} />}
      asides={asides}
      current={open}
      onPick={setOpen}
      onNew={() => setOpen(NEW)}
      onClear={(id) => {
        if (id !== NEW) chatStore.clear(id)
        if (id === open) setOpen(null)
      }}
      text={{ coordinator: 'Home', newAside: 'New chat', add: 'New chat', label: 'Home and its chats', search: 'Search chats' }}
    />
  )
  if (open === null)
    return (
      <div className={s.today}>
        <Real {...props} elsewhere={bar} />
      </div>
    )
  return (
    <Frame props={props}>
      <div className={s.open}>
        <div className={s.top}>{bar}</div>
        <div className={s.body}>
          {chat !== undefined ? (
            <ChatPane
              threadId={chat.threadId}
              onBack={() => setOpen(null)}
              bar={
                <ChatMoves
                  projects={projects}
                  onTask={(project) => {
                    chatStore.move(chat.threadId, project.name)
                    setOpen(null)
                  }}
                  onClear={() => {
                    chatStore.clear(chat.threadId)
                    setOpen(null)
                  }}
                />
              }
            />
          ) : (
            <div className={s.fresh}>
              <ChatComposer autoFocus onSend={(text) => setOpen(chatStore.start(text).threadId)} placeholder="Ask anything" />
            </div>
          )}
        </div>
      </div>
    </Frame>
  )
}
