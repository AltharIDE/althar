import { useState } from 'react'

import { Brand, BrandMark, Icon } from '@althar/ui/foundations'
import type { HomeProps } from '@althar/ui/screens'

import { type Chat, chatStore, KEEP_DAYS, useChats } from '../chats/engine'
import { Card, Drawing, Ground, Node, Steps, type Wire } from '../drawn/Drawing'
import { MACHINE } from '../extra'
import { ChatComposer, ChatMoves, ChatPane, movedWords, Needs } from '../Frame'
import { PROJECT_REFS } from '../projects'
import s from './AskMac.module.css'

/*
 * M · Ask, drawn: a chat on no project, as the site would draw it. This Mac is the node; a wire runs down to the line
 * you ask on, and from it to this week's chats, each a card with the first thing its agent ran and a track of the days
 * it has left. What's asked opens as a card on the same wire, lit while its agent works.
 */

const DAY_MS = 86_400_000
const weekdayOf = (iso: string, days = 0) =>
  new Date(new Date(iso).getTime() + days * DAY_MS).toLocaleDateString('en-GB', { weekday: 'long' })

/** The first command its agent ran, to stand for what the chat did. */
const commandOf = (chat: Chat): string | undefined => {
  for (const item of chat.items) {
    const content = (item as { content?: { command?: unknown } }).content
    if (typeof content?.command === 'string') return content.command
  }
  return undefined
}

function ChatCard({ chat, now, onOpen }: { chat: Chat; now: number; onOpen: () => void }) {
  const age = (now - new Date(chat.latestAt).getTime()) / DAY_MS
  const left = Math.max(1, Math.ceil(KEEP_DAYS - age))
  const command = commandOf(chat)
  return (
    <Card as="li" anchor={`chat-${chat.threadId}`} tone={left <= 2 ? 'dim' : 'idle'} className={s.chat}>
      <button type="button" className={s.chatButton} onClick={onOpen}>
        <span className={s.chatTop}>
          <BrandMark brand={chat.agentId === 'codex' ? Brand.Codex : Brand.ClaudeCode} size={15} />
          <span className={s.idx}>{left === 1 ? '1 day' : `${left} days`}</span>
        </span>
        <span className={s.chatTitle}>{chat.title}</span>
        <code className={s.command}>{command === undefined ? '—' : `$ ${command}`}</code>
        <Steps
          className={s.days}
          steps={Array.from({ length: KEEP_DAYS }, (_, i) => ({
            name: `Day ${i + 1}`,
            state: i < left ? ('done' as const) : ('ahead' as const),
          }))}
        />
        <span className={s.clears}>Clears {weekdayOf(chat.latestAt, KEEP_DAYS)}</span>
      </button>
    </Card>
  )
}

export function AskMac({ props }: { props: HomeProps }) {
  useChats()
  const [open, setOpen] = useState<string | null>(null)
  const [needsOpen, setNeedsOpen] = useState(false)
  const [moved, setMoved] = useState<string | null>(null)
  const chat = open === null ? undefined : chatStore.get(open)
  const needs = props.needs ?? []

  if (chat !== undefined && chat.movedTo === undefined) {
    const wires: Wire[] = [{ from: 'mac', to: 'open-chat', tone: chat.running ? 'live' : 'idle' }]
    return (
      <Ground className={s.openPage}>
        <Drawing wires={wires} className={s.openSheet}>
          <button type="button" className={s.back} onClick={() => setOpen(null)}>
            <Icon name="chevronL" size={14} /> This Mac
          </button>
          <div className={s.head}>
            <Node anchor="mac" size={48} tone={chat.running ? 'live' : 'idle'}>
              <Icon name="computer" size={20} />
            </Node>
            <div className={s.label}>
              <span className={s.name}>{chat.title}</span>
              <span className={s.line}>Clears {weekdayOf(chat.latestAt, KEEP_DAYS)}, a week after the last word</span>
            </div>
          </div>
          <Card anchor="open-chat" tone={chat.running ? 'live' : 'idle'} className={s.thread}>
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
          </Card>
        </Drawing>
      </Ground>
    )
  }

  const now = Date.now()
  const chats = chatStore.open().slice(0, 3)
  const wires: Wire[] = [{ from: 'mac', to: 'ask' }, ...chats.map((one) => ({ from: 'ask', to: `chat-${one.threadId}` }))]
  return (
    <Ground className={s.page}>
      {needs.length > 0 && (
        <div className={s.needsAt}>
          <button type="button" className={s.needs} aria-expanded={needsOpen} onClick={() => setNeedsOpen((was) => !was)}>
            <span className={s.dot} />
            {needs.length === 1 ? '1 thing needs you' : `${needs.length} things need you`}
            <Icon name={needsOpen ? 'chevronU' : 'chevronD'} size={12} />
          </button>
          {needsOpen && (
            <Card className={s.needsCard} tone="call">
              <Needs needs={needs} title="Needs you" />
            </Card>
          )}
        </div>
      )}
      <Drawing wires={wires} className={s.sheet}>
        <div className={s.head}>
          <Node anchor="mac" size={64}>
            <Icon name="computer" size={26} />
          </Node>
          <div className={s.label}>
            <span className={s.name}>{MACHINE.name}</span>
            <span className={s.line}>
              {MACHINE.model}, {MACHINE.chip}
            </span>
          </div>
        </div>
        <div className={s.askAt} data-anchor="ask">
          <ChatComposer
            className={s.ask}
            placeholder="Ask anything about this Mac"
            onSend={(text) => {
              setMoved(null)
              setOpen(chatStore.start(text).threadId)
            }}
          />
        </div>
        {chats.length > 0 && (
          <ul className={s.chats} aria-label="This week’s chats">
            {chats.map((one) => (
              <ChatCard key={one.threadId} chat={one} now={now} onOpen={() => setOpen(one.threadId)} />
            ))}
          </ul>
        )}
        {moved !== null && <p className={s.moved}>{moved}</p>}
      </Drawing>
    </Ground>
  )
}
