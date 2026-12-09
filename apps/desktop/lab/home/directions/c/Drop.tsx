import { useEffect, useRef, useState } from 'react'

import { ChromeButton } from '@althar/ui/chrome'
import { chord, keys } from '@althar/ui/foundations'
import { LinkButton, LiveDot, Popover } from '@althar/ui/primitives'

import { usePick } from '../../state'
import { useServices } from '../../../../src/renderer/data/Services'
import { chatStore, useChats } from '../chats/engine'
import { ChatComposer, ChatMoves, ChatPane } from '../Frame'
import { PROJECT_REFS } from '../projects'
import s from './Drop.module.css'

/*
 * C · Drop-down: a chat isn't a place. Ask sits beside This Mac in the window's bar, on every screen; pressed (or
 * ⇧⌘A) it drops a composer under it, and once something is asked, the sheet grows into the chat: the real conversation,
 * its composer, Make it a task. There is only ever one: New chat throws the one there away and starts again. Closed
 * while its agent works, Ask keeps a still dot; an answer not read yet marks it. The home itself is today's.
 */

const KEY = chord(keys.mod, keys.shift, 'A')

export function LabBarAsk() {
  const pick = usePick()
  if (pick !== 'c') return null
  return <Drop />
}

function Drop() {
  useChats()
  useServices()
  const [open, setOpen] = useState(false)
  const [current, setCurrent] = useState<string | null>(null)
  const [unread, setUnread] = useState(false)
  const chat = current === null ? undefined : chatStore.get(current)
  const running = chat?.running === true
  // An answer that lands while the sheet is shut waits to be read, marked on Ask.
  const was = useRef(running)
  useEffect(() => {
    if (was.current && !running && !open) setUnread(true)
    was.current = running
  }, [running, open])
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.shiftKey && event.key.toLowerCase() === 'a') {
        event.preventDefault()
        setOpen((now) => !now)
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  const show = (next: boolean) => {
    setOpen(next)
    if (next) setUnread(false)
  }
  return (
    <span className={s.ask}>
      <Popover
        label="Ask"
        placement="below"
        align="start"
        width={chat === undefined ? 520 : 600}
        padded={false}
        open={open}
        onOpenChange={show}
        trigger={
          <ChromeButton
            data-lab-ask=""
            icon="comment"
            label="Ask"
            kbd={KEY}
            expanded={open}
            {...(unread ? { mark: 'An answer you haven’t read' } : {})}
          />
        }
      >
        {chat === undefined ? (
          <div className={s.short}>
            <ChatComposer
              autoFocus
              onSend={(text) => setCurrent(chatStore.start(text).threadId)}
              suggestion="Look around this Mac and see what space we can free up"
            />
          </div>
        ) : (
          <div className={s.sheet}>
            <header className={s.head}>
              <span className={s.title}>{chat.title}</span>
              <LinkButton
                onClick={() => {
                  chatStore.clear(chat.threadId)
                  setCurrent(null)
                }}
              >
                New chat
              </LinkButton>
            </header>
            <div className={s.body}>
              <ChatPane
                threadId={chat.threadId}
                onBack={() => show(false)}
                bar={
                  <ChatMoves
                    projects={PROJECT_REFS}
                    onTask={(project) => {
                      chatStore.move(chat.threadId, project.name)
                      setCurrent(null)
                      show(false)
                    }}
                  />
                }
              />
            </div>
          </div>
        )}
      </Popover>
      {running && !open && <LiveDot className={s.live} />}
    </span>
  )
}
