import { useState } from 'react'

import { Icon, ProjectMark } from '@althar/ui/foundations'
import type { ProjectRef } from '@althar/ui/home'
import { LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ago, MINUTE, useNow } from '../../../../src/renderer/shared/words/time'
import { type Chat, chatStore, useChats } from '../chats/engine'
import { ChatComposer, ChatList, ChatMoves, ChatPane, Frame, movedWords, Needs } from '../Frame'
import s from './Noticed.module.css'

/*
 * B · Noticed: A, with This Mac speaking first. Before you ask, Althar has looked around: the disk nearly full and
 * what of it can go, a lab still holding a port, Spotlight busy on the worktrees. Each says it with the one figure
 * that matters and offers your reply, in your words, as a bubble you could send: press one and it's sent, the chat
 * opens with what This Mac said first. Back home, the notice carries on from where the chat is: still at it, a
 * question asked back as another reply, or done. The composer under it is for anything else.
 */

const LOOKED = new Date(Date.now() - 12 * MINUTE).toISOString()

/** A reply the person could send to a notice: its words on the bubble, and what's said with them. */
interface Reply {
  readonly label: string
  readonly says: string
}

interface Notice {
  readonly key: string
  /** The chat's title, once it's one. */
  readonly title: string
  /** What This Mac said, as the chat's first words. */
  readonly opening: string
  readonly replies: readonly Reply[]
}

const DISK: Notice = {
  key: 'disk',
  title: 'Free up disk space',
  opening: 'Your disk is **95% full**: 55 GB free of 926 GB. About **75 GB** of it can go without losing anything.',
  replies: [
    { label: 'What’s taking it?', says: 'What’s taking the space?' },
    { label: 'Clear the 75 GB', says: 'Clear the 75 GB that can go' },
  ],
}
const PORT: Notice = {
  key: 'port',
  title: 'What’s on port 6196',
  opening:
    'Port **6196** is still held by the Chrome and settings lab, which althar’s task *Prototype: window chrome, coordinator bar, settings* started two hours ago.',
  replies: [{ label: 'Stop it', says: 'Stop it' }],
}
const SPOTLIGHT: Notice = {
  key: 'spotlight',
  title: 'Spotlight on ~/Charrette',
  opening: 'Spotlight is at **212% CPU**, indexing the 38 worktrees in `~/Charrette`. It starts again with every task’s install.',
  replies: [{ label: 'Leave ~/Charrette out', says: 'Leave ~/Charrette out of Spotlight' }],
}

/** The disk, in gigabytes: what stays, what could go with care, what can go, what's free. */
const GB = { total: 926, stays: 769, care: 27, canGo: 75, free: 55 }

/** Spotlight's CPU over the last half hour, each from 0 to 1: quiet, until the installs. */
const CPU = [0.1, 0.12, 0.09, 0.14, 0.11, 0.13, 0.1, 0.16, 0.12, 0.44, 0.68, 0.82, 0.74, 0.9, 0.86, 0.95, 0.88, 1, 0.92, 0.97, 0.9, 0.94]

/** Where a notice stands, from the chat it started, if it did. */
type Stand = { kind: 'said' } | { kind: 'working'; chat: Chat } | { kind: 'asked'; chat: Chat; next: Reply } | { kind: 'done'; chat: Chat }

const standOf = (chat: Chat | undefined): Stand => {
  if (chat === undefined) return { kind: 'said' }
  if (chat.running) return { kind: 'working', chat }
  const next = chat.answer?.next
  if (next !== undefined) return { kind: 'asked', chat, next: { label: next.label, says: next.says } }
  return { kind: 'done', chat }
}

export function Noticed({ props }: { props: HomeProps }) {
  useChats()
  const now = useNow(true, MINUTE)
  const [open, setOpen] = useState<string | null>(null)
  const [moved, setMoved] = useState<string | null>(null)
  const chats = chatStore.open()
  const chat = open === null ? undefined : chatStore.get(open)
  const projects = props.projects.map((one) => one.project)
  const althar = projects.find((one) => one.name === 'althar')
  const side = <ChatList chats={chats} open={open} now={now} onOpen={setOpen} onNew={() => setOpen(null)} moved={moved} />

  /** The chat a notice started, while it's still on This Mac. */
  const chatOf = (notice: Notice) => chats.find((one) => one.from === notice.key)

  /** Sends a reply: to the notice's chat if it has one, or as the first word of a new one after what This Mac said. */
  const reply = (notice: Notice, said: Reply) => {
    setMoved(null)
    const started = chatOf(notice)
    if (started !== undefined) {
      chatStore.send(started.threadId, said.says)
      setOpen(started.threadId)
      return
    }
    setOpen(chatStore.start(said.says, { opening: notice.opening, title: notice.title, from: notice.key }).threadId)
  }

  if (chat !== undefined)
    return (
      <Frame props={props} side={side}>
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
      </Frame>
    )

  const disk = standOf(chatOf(DISK))
  const port = standOf(chatOf(PORT))
  const spotlight = standOf(chatOf(SPOTLIGHT))
  const cleared = disk.kind === 'done' && disk.chat.answer?.figure === '130'

  return (
    <Frame props={props} side={side}>
      <section className={s.said} aria-label="What This Mac noticed">
        <header className={s.who}>
          <span className={s.avatar}>
            <Icon name="computer" size={15} />
          </span>
          <span className={s.name}>This Mac</span>
          <span className={s.when}>looked around {ago(LOOKED, new Date(now))}</span>
        </header>

        <article className={s.disk}>
          <p className={s.line}>
            {cleared ? (
              <>
                <strong className={s.good}>130 GB free now</strong>, up from 55. Docker and old node_modules are as they were.
              </>
            ) : (
              <>
                Your disk is <strong className={s.hot}>95% full</strong>. <strong>75 GB</strong> of it can go without losing anything.
              </>
            )}
          </p>
          <DiskBar cleared={cleared} />
          <Answering stand={disk} notice={DISK} onReply={reply} onOpen={setOpen} />
        </article>

        <article className={s.row}>
          <span className={s.port}>:6196</span>
          <p className={s.line}>
            {port.kind === 'done' ? (
              <>
                <strong>Port 6196 is free.</strong> The lab is stopped; its task can start it again.
              </>
            ) : (
              <>
                <strong>Port 6196 is still held</strong> by the Chrome and settings lab that <Mark project={althar} />
                althar’s window chrome task started 2h ago.
              </>
            )}
          </p>
          <Answering stand={port} notice={PORT} onReply={reply} onOpen={setOpen} />
        </article>

        <article className={s.row}>
          <Spark quiet={spotlight.kind === 'done'} />
          <p className={s.line}>
            {spotlight.kind === 'done' ? (
              <>
                <strong>Spotlight leaves ~/Charrette alone now.</strong> The fans can rest.
              </>
            ) : (
              <>
                <strong>Spotlight is at 212% CPU</strong>, indexing the 38 worktrees in ~/Charrette, again with every task’s install.
              </>
            )}
          </p>
          <Answering stand={spotlight} notice={SPOTLIGHT} onReply={reply} onOpen={setOpen} />
        </article>
      </section>

      <div className={s.ask}>
        <ChatComposer
          className={s.composer}
          placeholder="Reply, or ask anything"
          onSend={(text) => {
            setMoved(null)
            setOpen(chatStore.start(text).threadId)
          }}
        />
      </div>

      <Needs needs={props.needs ?? []} />
    </Frame>
  )
}

/** A project's mark, inline in a sentence. */
function Mark({ project }: { project: ProjectRef | undefined }) {
  if (project === undefined) return null
  return (
    <span className={s.mark}>
      <ProjectMark seed={project.seed} ink={project.ink} size={14} />
    </span>
  )
}

/** The disk as one bar: what stays, what could go with care, what can go, and what's free. */
function DiskBar({ cleared }: { cleared: boolean }) {
  const free = cleared ? GB.free + GB.canGo : GB.free
  const parts: ReadonlyArray<{ key: string; gb: number; className: string | undefined }> = [
    { key: 'stays', gb: GB.stays, className: s.stays },
    { key: 'care', gb: GB.care, className: s.care },
    ...(cleared ? [] : [{ key: 'canGo', gb: GB.canGo, className: s.canGo }]),
    ...(cleared ? [{ key: 'freed', gb: GB.canGo, className: s.freed }] : []),
    { key: 'free', gb: GB.free, className: s.free },
  ]
  return (
    <div className={s.diskBar}>
      <div className={s.bar} role="img" aria-label={`${GB.total - free} GB used of ${GB.total} GB, ${free} GB free`}>
        {parts.map((part) => (
          <span key={part.key} className={part.className} style={{ flexGrow: part.gb }} />
        ))}
      </div>
      <div className={s.legend}>
        {!cleared && (
          <span className={s.key}>
            <i className={s.canGo} />
            Can go <b>75 GB</b>
          </span>
        )}
        <span className={s.key}>
          <i className={s.care} />
          Docker, old node_modules <b>27 GB</b>
        </span>
        <span className={s.key}>
          <i className={cleared ? s.freed : s.free} />
          Free <b>{free} GB</b>
        </span>
        <span className={s.total}>{GB.total} GB</span>
      </div>
    </div>
  )
}

/** Spotlight's CPU, the last half hour: quiet, then hot from the installs on. */
function Spark({ quiet }: { quiet: boolean }) {
  const bars = quiet ? [...CPU.slice(0, -4), 0.08, 0.06, 0.05, 0.05] : CPU
  return (
    <span className={s.spark} role="img" aria-label={quiet ? 'Spotlight is quiet' : 'Spotlight busy the last 20 minutes'}>
      {bars.map((level, i) => (
        <i key={i} className={level > 0.3 ? s.hotBar : undefined} style={{ height: `${3 + level * 19}px` }} />
      ))}
    </span>
  )
}

/** What the person last said in a chat: the reply that's been sent. */
const lastSaid = (chat: Chat) => {
  const said = chat.items.findLast((item) => item.kind === 'user_message')
  return said?.kind === 'user_message' ? said.content.text : ''
}

/** Under a notice: the replies you could send, or where its chat stands, with the way into it. */
function Answering({
  stand,
  notice,
  onReply,
  onOpen,
}: {
  stand: Stand
  notice: Notice
  onReply: (notice: Notice, said: Reply) => void
  onOpen: (threadId: string) => void
}) {
  if (stand.kind === 'said')
    return (
      <div className={s.replies}>
        {notice.replies.map((one) => (
          <button key={one.label} type="button" className={s.reply} onClick={() => onReply(notice, one)}>
            {one.label}
          </button>
        ))}
      </div>
    )
  return (
    <div className={s.replies}>
      <span className={s.sent}>{lastSaid(stand.chat)}</span>
      {stand.kind === 'working' && <LiveDot />}
      {stand.kind === 'done' && <Icon name="check" size={14} className={s.check} />}
      <button type="button" className={s.into} onClick={() => onOpen(stand.chat.threadId)}>
        Open the chat
      </button>
      {stand.kind === 'asked' && (
        <button type="button" className={s.reply} onClick={() => onReply(notice, stand.next)}>
          {stand.next.label}
        </button>
      )}
    </div>
  )
}
