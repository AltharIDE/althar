import { useEffect, useId, useRef, useState } from 'react'

import { chord, Icon, keys } from '@althar/ui/foundations'
import { Button, Heading, Kbd, LiveDot, Spinner } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ago, MINUTE, useNow } from '../../../../src/renderer/shared/words/time'
import { type Chat, chatStore, useChats } from '../chats/engine'
import { ChatComposer, Frame, movedWords, Needs, OpenChat, previewOf } from '../Frame'
import s from './SayIt.module.css'

/*
 * C · Say it: A, voice first. The home's one thing to do is a microphone: press it, or hold ⌘⇧D, and say what you
 * need. What's heard lands large where you'd type, the newest word faint until it settles, and the ring round the
 * microphone moves with your voice. Stop, or fall quiet, and it's written down and sent: the chat opens on it. Typing
 * is a press away. Your chats are kept as you said them, each with what came of it, the latest first.
 */

const SHORTCUT = chord(keys.mod, keys.shift, 'D')

/** What the lab hears, a word at a time, whatever is said: there's no microphone here. */
const HEARD = 'Look around my computer and see what space we can free up'.split(' ')
const TICK = 80
const FIRST = 520
const EACH = 290
/** How long a quiet after the last word ends it. */
const QUIET = 1100
const WRITING = 850
const RING = 84

type Phase = 'rest' | 'listening' | 'writing' | 'typing'

/** How many words are heard after so long. */
const heardAt = (ms: number) => Math.max(0, Math.min(HEARD.length, Math.floor((ms - FIRST) / EACH) + 1))

/** How loud, round the ring: a voice that moves, and falls quiet after the last word. */
const levelsAt = (tick: number): number[] => {
  const ms = tick * TICK
  const end = FIRST + HEARD.length * EACH
  const voice = ms < FIRST - 200 ? 0.15 : ms > end ? Math.max(0.08, 1 - (ms - end) / 500) : 1
  return Array.from({ length: RING }, (_, i) => {
    const wave = Math.abs(Math.sin(i * 0.15 + tick * 0.35) * Math.cos(i * 0.31 - tick * 0.2))
    const flutter = 0.5 + 0.5 * Math.sin(i * 0.9 + tick * 0.8)
    return voice * (0.12 + 0.88 * wave * (0.8 + 0.2 * flutter))
  })
}

const clockOf = (ms: number) => {
  const seconds = Math.floor(ms / 1000)
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
}

/** What the person first said in a chat. */
const saidIn = (chat: Chat) => {
  const first = chat.items.find((item) => item.kind === 'user_message')
  return first?.kind === 'user_message' ? first.content.text : chat.title
}

export function SayIt({ props }: { props: HomeProps }) {
  useChats()
  const now = useNow(true, MINUTE)
  const [open, setOpen] = useState<string | null>(null)
  const [moved, setMoved] = useState<string | null>(null)
  const [phase, setPhase] = useState<Phase>('rest')
  const [tick, setTick] = useState(0)
  const [kept, setKept] = useState(0)
  const timers = useRef<number[]>([])
  const historyId = useId()
  const chats = chatStore.open()
  const chat = open === null ? undefined : chatStore.get(open)
  const projects = props.projects.map((one) => one.project)

  const listening = phase === 'listening'
  useEffect(() => {
    if (!listening) return
    const every = window.setInterval(() => setTick((one) => one + 1), TICK)
    return () => window.clearInterval(every)
  }, [listening])
  useEffect(() => () => timers.current.forEach((one) => window.clearTimeout(one)), [])

  const ms = tick * TICK
  const heard = phase === 'writing' ? kept : heardAt(ms)
  const settled = listening ? Math.max(0, heard - 1) : heard

  const later = (wait: number, then: () => void) => {
    timers.current.push(window.setTimeout(then, wait))
  }
  const cancel = () => {
    timers.current.forEach((one) => window.clearTimeout(one))
    timers.current = []
  }
  /** Writes down what was heard, and sends it: the chat opens on it. */
  const finish = (words: number) => {
    cancel()
    setKept(words)
    setPhase('writing')
    later(WRITING, () => {
      setPhase('rest')
      setTick(0)
      if (words === 0) return
      setMoved(null)
      setOpen(chatStore.start(HEARD.slice(0, words).join(' ').toLowerCase()).threadId)
    })
  }
  const listen = () => {
    cancel()
    setTick(0)
    setPhase('listening')
    later(FIRST + HEARD.length * EACH + QUIET, () => finish(HEARD.length))
  }
  const discard = () => {
    cancel()
    setTick(0)
    setPhase('rest')
  }

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!(event.metaKey && event.shiftKey && event.key.toLowerCase() === 'd')) return
      event.preventDefault()
      if (phase === 'listening') finish(heardAt(tick * TICK))
      else if (phase === 'rest' || phase === 'typing') listen()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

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

  const levels = listening ? levelsAt(tick) : null

  return (
    <Frame props={props}>
      <section className={s.stage} aria-label="Say it" data-phase={phase}>
        <div className={s.dial}>
          <svg className={s.ring} viewBox="0 0 240 240" aria-hidden="true">
            {Array.from({ length: RING }, (_, i) => {
              const angle = (i / RING) * Math.PI * 2 - Math.PI / 2
              const length = levels === null ? 3 : 3 + levels[i]! * 26
              const from = 64
              return (
                <line
                  key={i}
                  x1={120 + Math.cos(angle) * from}
                  y1={120 + Math.sin(angle) * from}
                  x2={120 + Math.cos(angle) * (from + length)}
                  y2={120 + Math.sin(angle) * (from + length)}
                />
              )
            })}
          </svg>
          <button
            type="button"
            className={s.mic}
            aria-pressed={listening}
            aria-label={listening ? 'Stop and send' : 'Say it'}
            onClick={() => (listening ? finish(heardAt(ms)) : phase === 'writing' ? undefined : listen())}
          >
            {phase === 'writing' ? <Spinner tone="onFill" /> : listening ? <span className={s.stop} /> : <Icon name="mic" size={30} />}
          </button>
        </div>

        {phase === 'typing' ? (
          <div className={s.typing}>
            <ChatComposer
              autoFocus
              className={s.composer}
              onSend={(text) => {
                setMoved(null)
                setPhase('rest')
                setOpen(chatStore.start(text).threadId)
              }}
              suggestion="Look around this Mac and see what space we can free up"
            />
          </div>
        ) : (
          <p className={s.words} aria-live="polite">
            {phase === 'rest' ? (
              <span className={s.waiting}>What do you need?</span>
            ) : (
              <>
                {HEARD.slice(0, settled).join(' ')}
                {listening && heard > settled && <span className={s.interim}> {HEARD[heard - 1]}</span>}
              </>
            )}
          </p>
        )}

        <div className={s.under}>
          {phase === 'rest' && (
            <>
              <span className={s.hint}>
                Press, or hold <Kbd>{SHORTCUT}</Kbd>
              </span>
              <span className={s.dot} aria-hidden="true" />
              <button type="button" className={s.swap} onClick={() => setPhase('typing')}>
                Type instead
              </button>
            </>
          )}
          {phase === 'typing' && (
            <button type="button" className={s.swap} onClick={listen}>
              <Icon name="mic" size={13} />
              Talk instead
            </button>
          )}
          {listening && (
            <>
              <span className={s.clock}>{clockOf(ms)}</span>
              <Button size="small" variant="ink" kbd={SHORTCUT} onClick={() => finish(heardAt(ms))}>
                Stop and send
              </Button>
              <Button size="small" variant="quiet" onClick={discard}>
                Throw it away
              </Button>
            </>
          )}
          {phase === 'writing' && <span className={s.hint}>Writing it down…</span>}
        </div>
      </section>

      <Needs needs={props.needs ?? []} />

      <section className={s.history} aria-labelledby={historyId}>
        <Heading level={2} id={historyId} className={s.historyTitle}>
          As you said it
        </Heading>
        <ol className={s.said}>
          {chats.map((one) => (
            <li key={one.threadId}>
              <button type="button" className={s.saidRow} onClick={() => setOpen(one.threadId)}>
                <span className={s.quote}>{saidIn(one)}</span>
                <span className={s.came}>
                  {one.running ? <LiveDot /> : <Icon name="answer" size={13} className={s.cameIcon} />}
                  <span className={s.cameText}>{one.answer === undefined ? previewOf(one) : answerLine(one)}</span>
                </span>
                <span className={s.ago}>{ago(one.latestAt, new Date(now))}</span>
              </button>
            </li>
          ))}
        </ol>
        {moved !== null && <p className={s.moved}>{moved}</p>}
      </section>
    </Frame>
  )
}

/** What came of a chat, in a line: its figure and what it is. */
const answerLine = (chat: Chat) => {
  const answer = chat.answer!
  return `${answer.figure}${answer.unit === undefined ? '' : answer.unit === '%' ? '%' : ` ${answer.unit}`} ${answer.lead}`
}
