import { useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import { IconButton, LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ago, MINUTE, useNow } from '../../../../src/renderer/shared/words/time'
import { chatStore, KEEP_DAYS, useChats } from '../chats/engine'
import { ChatComposer, ChatHead, ChatMoves, ChatPane, Frame, movedWords, Needs, previewOf, Section } from '../Frame'
import s from './Recent.module.css'

/*
 * C · Chats in the middle: A, with the chats taken from the side into the page. Under the line you ask on and what
 * needs you, this week's chats, each with the last thing its agent said, so you know which one before opening it;
 * the side is the projects alone, as today. An open chat has a head: back home, its title, the day it clears.
 */

export function Recent({ props }: { props: HomeProps }) {
  useChats()
  const now = useNow(true, MINUTE)
  const [open, setOpen] = useState<string | null>(null)
  const [moved, setMoved] = useState<string | null>(null)
  const chats = chatStore.open()
  const chat = open === null ? undefined : chatStore.get(open)
  const projects = props.projects.map((one) => one.project)

  return (
    <Frame props={props}>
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
        <>
          <div className={s.ask}>
            <ChatComposer
              className={s.composer}
              onSend={(text) => {
                setMoved(null)
                setOpen(chatStore.start(text).threadId)
              }}
              suggestion="Look around this Mac and see what space we can free up"
            />
          </div>
          <Needs needs={props.needs ?? []} />
          {(chats.length > 0 || moved !== null) && (
            <Section title="Chats" end={<span className={s.keep}>Each clears after {KEEP_DAYS} days of quiet</span>}>
              {chats.length > 0 && (
                <ul className={s.list}>
                  {chats.map((one) => {
                    const preview = previewOf(one)
                    return (
                      <li key={one.threadId} className={s.item}>
                        <button type="button" className={s.row} onClick={() => setOpen(one.threadId)}>
                          <span className={s.icon}>{one.running ? <LiveDot /> : <Icon name="comment" size={15} />}</span>
                          <span className={s.words}>
                            <span className={s.title}>{one.title}</span>
                            {preview !== undefined && <span className={s.preview}>{preview}</span>}
                          </span>
                          <span className={s.when}>{one.running ? 'Working' : ago(one.latestAt, new Date(now))}</span>
                        </button>
                        <IconButton
                          icon="close"
                          size="small"
                          label={`Clear “${one.title}”`}
                          className={s.clear}
                          onClick={() => chatStore.clear(one.threadId)}
                        />
                      </li>
                    )
                  })}
                </ul>
              )}
              {moved !== null && <p className={s.moved}>{moved}</p>}
            </Section>
          )}
        </>
      )}
    </Frame>
  )
}
