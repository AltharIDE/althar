import { useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import { Heading } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ago } from '../../../../src/renderer/shared/words/time'
import { chatStore, KEEP_DAYS, useChats } from '../chats/engine'
import { ChatComposer, ChatMoves, ChatPane, movedWords, Needs } from '../Frame'
import { PROJECT_REFS } from '../projects'
import s from './BlankPage.module.css'

/*
 * I · Blank page: a chat on no project as a sheet you write on. The home is a page with one line to write on, set
 * large, and under it this week's chats, each saying the day it clears, the older the fainter. What's asked becomes a
 * page of its own: its name set as the title, the real conversation under it at reading width. What needs you is one
 * quiet line at the top, opened in place.
 */

const DAY_MS = 86_400_000
const clearsOn = (latestAt: string) =>
  new Date(new Date(latestAt).getTime() + KEEP_DAYS * DAY_MS).toLocaleDateString('en-GB', { weekday: 'long' })

export function BlankPage({ props }: { props: HomeProps }) {
  useChats()
  const [open, setOpen] = useState<string | null>(null)
  const [needsOpen, setNeedsOpen] = useState(false)
  const [moved, setMoved] = useState<string | null>(null)
  const chat = open === null ? undefined : chatStore.get(open)
  const needs = props.needs ?? []

  if (chat !== undefined && chat.movedTo === undefined)
    return (
      <div className={s.page}>
        <div className={s.reading}>
          <header className={s.readingHead}>
            <button type="button" className={s.back} onClick={() => setOpen(null)}>
              <Icon name="chevronL" size={14} /> This Mac
            </button>
            <Heading level={1} className={s.asked}>
              {chat.title}
            </Heading>
            <p className={s.meta}>Clears {clearsOn(chat.latestAt)}, a week after the last word</p>
          </header>
          <div className={s.thread}>
            <ChatPane
              threadId={chat.threadId}
              onBack={() => setOpen(null)}
              bar={
                <ChatMoves
                  projects={PROJECT_REFS}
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
      </div>
    )

  const now = Date.now()
  const chats = chatStore.open()
  return (
    <div className={s.page}>
      <div className={s.sheet}>
        <header className={s.top} data-open={needsOpen || undefined}>
          <span className={s.where}>
            <Icon name="computer" size={15} /> This Mac
          </span>
          {needs.length > 0 && (
            <button type="button" className={s.needs} aria-expanded={needsOpen} onClick={() => setNeedsOpen((was) => !was)}>
              <span className={s.dot} />
              {needs.length === 1 ? '1 thing needs you' : `${needs.length} things need you`}
              <Icon name={needsOpen ? 'chevronU' : 'chevronD'} size={12} />
            </button>
          )}
        </header>
        {needsOpen && (
          <div className={s.needsList}>
            <Needs needs={needs} title="Needs you" />
          </div>
        )}
        <ChatComposer
          className={s.big}
          placeholder="What do you want to look into?"
          onSend={(text) => {
            setMoved(null)
            setOpen(chatStore.start(text).threadId)
          }}
        />
        {(chats.length > 0 || moved !== null) && (
          <section className={s.week} aria-labelledby="lab-week">
            <Heading level={2} id="lab-week" className={s.weekHead}>
              This week
            </Heading>
            <ul className={s.chats}>
              {chats.map((one) => {
                const age = (now - new Date(one.latestAt).getTime()) / DAY_MS
                return (
                  <li key={one.threadId} style={{ opacity: 1 - Math.min(1, age / KEEP_DAYS) * 0.5 }}>
                    <button type="button" className={s.chat} onClick={() => setOpen(one.threadId)}>
                      <span className={s.chatTitle}>{one.title}</span>
                      <span className={s.chatWhen}>{ago(one.latestAt, new Date(now))}</span>
                      <span className={s.chatClears}>Clears {clearsOn(one.latestAt)}</span>
                    </button>
                  </li>
                )
              })}
            </ul>
            {moved !== null && <p className={s.moved}>{moved}</p>}
          </section>
        )}
      </div>
    </div>
  )
}
