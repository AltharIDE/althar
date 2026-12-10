import { useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import type { HomeProps } from '@althar/ui/screens'

import { MINUTE, useNow } from '../../../../src/renderer/shared/words/time'
import { chatStore, useChats } from '../chats/engine'
import { ChatComposer, ChatHead, ChatList, ChatMoves, ChatPane, Frame, movedWords, Needs } from '../Frame'
import s from './Foot.module.css'

/*
 * B · At the foot: A, with the line you ask on at the foot of the middle, where an open chat's composer is. What
 * needs you reads from the top, as today; ask, and the conversation grows above the composer without it moving.
 * An open chat has a head: back home, its title, the day it clears.
 */

export function Foot({ props }: { props: HomeProps }) {
  useChats()
  const now = useNow(true, MINUTE)
  const [open, setOpen] = useState<string | null>(null)
  const [moved, setMoved] = useState<string | null>(null)
  const chats = chatStore.open()
  const chat = open === null ? undefined : chatStore.get(open)
  const projects = props.projects.map((one) => one.project)
  const needs = props.needs ?? []

  return (
    <Frame props={props} side={<ChatList chats={chats} open={open} now={now} onOpen={setOpen} onNew={() => setOpen(null)} moved={moved} />}>
      {chat !== undefined ? (
        <div className={s.fill}>
          <ChatHead chat={chat} onBack={() => setOpen(null)} />
          <div className={s.pane}>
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
        </div>
      ) : (
        <div className={s.fill}>
          <div className={s.above}>
            {needs.length > 0 ? (
              <div className={s.aboveIn}>
                <Needs needs={needs} />
              </div>
            ) : (
              <div className={s.rest}>
                <span className={s.restMark}>
                  <Icon name="check" size={16} />
                </span>
                <p className={s.restTitle}>Nothing needs you</p>
                <p className={s.restLine}>When an agent waits on your word, it’s here, to answer in place.</p>
              </div>
            )}
          </div>
          <div className={s.foot}>
            <ChatComposer
              placeholder="Ask anything on this Mac"
              suggestion="Look around this Mac and see what space we can free up"
              onSend={(text) => {
                setMoved(null)
                setOpen(chatStore.start(text).threadId)
              }}
            />
          </div>
        </div>
      )}
    </Frame>
  )
}
