import { useId, useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import { Button, Heading, LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ago, MINUTE, useNow } from '../../../../src/renderer/shared/words/time'
import { type Chat, chatStore, useChats } from '../chats/engine'
import { ChatComposer, clearsOn, Frame, movedWords, Needs, OpenChat, previewOf } from '../Frame'
import s from './Answers.module.css'

/*
 * D · Answers: A, where a chat leaves its answer rather than a transcript. Ask, and the home stays: a card takes the
 * first place, showing the commands as they run, then turns into what it came to, one figure large and a line saying
 * what it is, with the step it offers next a press away (Clear them, Stop it), taken there without opening anything.
 * The conversation is under the card, a press away. Each card says the day it clears; the chats leave the side.
 */

/** The commands its agent ran since it was last said to, the latest last. */
const commandsOf = (chat: Chat) => {
  const from = chat.items.findLastIndex((item) => item.kind === 'user_message')
  return chat.items
    .slice(from + 1)
    .flatMap((item) =>
      item.kind === 'tool_call' && item.content.command !== null
        ? [{ id: item.id, command: item.content.command, running: item.content.status === 'in_progress' }]
        : [],
    )
}

export function Answers({ props }: { props: HomeProps }) {
  useChats()
  const now = useNow(true, MINUTE)
  const [open, setOpen] = useState<string | null>(null)
  const [moved, setMoved] = useState<string | null>(null)
  const headingId = useId()
  const chats = chatStore.open()
  const chat = open === null ? undefined : chatStore.get(open)
  const projects = props.projects.map((one) => one.project)

  if (chat !== undefined)
    return (
      <Frame props={props}>
        <OpenChat
          chat={chat}
          projects={projects}
          onBack={() => setOpen(null)}
          onMoved={(project) => {
            chatStore.move(chat.threadId, project.name)
            setMoved(movedWords(chat.title, project.name))
            setOpen(null)
          }}
          onClear={() => {
            chatStore.clear(chat.threadId)
            setOpen(null)
          }}
        />
      </Frame>
    )

  return (
    <Frame props={props}>
      <div className={s.ask}>
        <ChatComposer
          className={s.composer}
          onSend={(text) => {
            setMoved(null)
            chatStore.start(text)
          }}
          suggestion="Look around this Mac and see what space we can free up"
        />
      </div>

      {chats.length > 0 && (
        <section className={s.answers} aria-labelledby={headingId}>
          <Heading level={2} id={headingId} className={s.title}>
            Answers
          </Heading>
          <div className={s.grid}>
            {chats.map((one, index) => (
              <Card key={one.threadId} chat={one} wide={index === 0} now={now} onOpen={() => setOpen(one.threadId)} />
            ))}
          </div>
          {moved !== null && <p className={s.moved}>{moved}</p>}
        </section>
      )}

      <Needs needs={props.needs ?? []} />
    </Frame>
  )
}

/** A chat as what it came to: its figure and line, the next step, or the commands while its agent is at it. */
function Card({ chat, wide, now, onOpen }: { chat: Chat; wide: boolean; now: string; onOpen: () => void }) {
  const answer = chat.running ? undefined : chat.answer
  const next = answer?.next
  const commands = commandsOf(chat)
  return (
    <article className={s.card} data-wide={wide} data-working={chat.running}>
      <button type="button" className={s.cover} onClick={onOpen} aria-label={`Open “${chat.title}”`} />
      <header className={s.head}>
        <span className={s.name}>{chat.title}</span>
        {chat.running ? <LiveDot /> : <span className={s.when}>{ago(chat.latestAt, new Date(now))}</span>}
      </header>

      {chat.running ? (
        <div className={s.run}>
          {commands.length === 0 && <span className={s.cmd}>Thinking</span>}
          {commands.slice(-3).map((one) => (
            <code key={one.id} className={s.cmd} data-running={one.running}>
              <span className={s.prompt}>$</span>
              <span className={s.cmdText}>{one.command}</span>
              {one.running && <span className={s.caret} aria-hidden="true" />}
            </code>
          ))}
        </div>
      ) : answer !== undefined ? (
        <div className={s.body}>
          <p className={s.figure}>
            {answer.figure}
            {answer.unit !== undefined && <span className={s.unit}>{answer.unit}</span>}
          </p>
          <p className={s.lead}>{answer.lead}</p>
        </div>
      ) : (
        <div className={s.body}>
          <p className={s.lead}>{previewOf(chat)}</p>
        </div>
      )}

      <footer className={s.foot}>
        {chat.running ? (
          <span className={s.count}>
            {commands.length} {commands.length === 1 ? 'command' : 'commands'}
          </span>
        ) : next !== undefined ? (
          <Button size="small" className={s.next} onClick={() => chatStore.send(chat.threadId, next.says)}>
            {next.label}
          </Button>
        ) : answer !== undefined ? (
          <span className={s.done}>
            <Icon name="check" size={13} />
            Done
          </span>
        ) : null}
        <span className={s.clears}>Clears {clearsOn(chat)}</span>
      </footer>
    </article>
  )
}
