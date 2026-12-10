import { useEffect, useState } from 'react'

import { IconButton } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { MINUTE, useNow } from '../../../../src/renderer/shared/words/time'
import { chatStore, useChats } from '../chats/engine'
import { ChatComposer, ChatList, ChatMoves, ChatPane, clearsOn, Frame, movedWords, Needs } from '../Frame'
import s from './Sheet.module.css'

/*
 * D · Sheet: A, with a chat as an errand on top of the home rather than in its place. Ask, or open one from the side,
 * and it rises as a sheet from the line you asked on, the home still there under it; Escape, the close button or a
 * press outside puts it away, and the home is as you left it. Make it a task and Clear sit in its head.
 */

export function Sheet({ props }: { props: HomeProps }) {
  useChats()
  const now = useNow(true, MINUTE)
  const [open, setOpen] = useState<string | null>(null)
  const [moved, setMoved] = useState<string | null>(null)
  const chats = chatStore.open()
  const chat = open === null ? undefined : chatStore.get(open)
  const projects = props.projects.map((one) => one.project)
  const shut = () => setOpen(null)

  useEffect(() => {
    if (open === null) return
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setOpen(null)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [open])

  return (
    <div className={s.wrap}>
      <Frame props={props} side={<ChatList chats={chats} open={open} now={now} onOpen={setOpen} onNew={shut} moved={moved} />}>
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
      </Frame>
      {chat !== undefined && chat.movedTo === undefined && (
        <div className={s.over}>
          <button type="button" className={s.scrim} aria-label="Put the chat away" tabIndex={-1} onClick={shut} />
          <section className={s.sheet} role="dialog" aria-modal="true" aria-labelledby="lab-sheet-title">
            <header className={s.head}>
              <h1 id="lab-sheet-title" className={s.title}>
                {chat.title}
              </h1>
              <span className={s.clears}>Clears {clearsOn(chat)}</span>
              <span className={s.moves}>
                <ChatMoves
                  placement="below"
                  projects={projects}
                  onTask={(project) => {
                    chatStore.move(chat.threadId, project.name)
                    setMoved(movedWords(chat.title, project.name))
                    shut()
                  }}
                  onClear={() => {
                    chatStore.clear(chat.threadId)
                    shut()
                  }}
                />
                <span className={s.rule} aria-hidden="true" />
                <IconButton icon="close" size="small" label="Put the chat away" onClick={shut} />
              </span>
            </header>
            <div className={s.pane}>
              <ChatPane threadId={chat.threadId} onBack={shut} />
            </div>
          </section>
        </div>
      )}
    </div>
  )
}
