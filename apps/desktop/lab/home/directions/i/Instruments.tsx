import { useState } from 'react'

import { Icon, Light } from '@althar/ui/foundations'
import { Button, Heading } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ago } from '../../../../src/renderer/shared/words/time'
import { chatStore, KEEP_DAYS, useChats } from '../chats/engine'
import { MACHINE, ROOM, RUNS } from '../extra'
import { ChatComposer, ChatMoves, ChatPane, movedWords, Needs } from '../Frame'
import { PROJECT_REFS } from '../projects'
import { DiskMap } from './DiskMap'
import { LoadMap } from './LoadMap'
import s from './Instruments.module.css'

/*
 * I · Instruments: a chat about this Mac that answers with a picture as well as words. Ask what space can go and the
 * disk draws itself as the agent measures it, what can go lit in cobalt, cleared with a press that says yes in the
 * chat; ask why it's slow and the processes stand as discs, the cause ringed. The words stay narrow at the left, the
 * picture takes the width. At rest the home is this Mac's three gauges, each the way into its chat, over Althar's
 * light; what needs you under them, as today; and the chats of the week, fading as they near the day they clear.
 */

const ASKS = {
  room: 'Look around my computer and see what space we can free up',
  load: 'Why is my Mac so slow today?',
  port: 'What’s on port 6196?',
}

const DAY_MS = 86_400_000

/** What a chat's picture is, by what it's about. */
const instrumentOf = (title: string) =>
  title === 'Free up disk space' ? 'disk' : title === 'Why the Mac is slow' ? 'load' : title.startsWith('What’s on port') ? 'port' : null

function PortCard() {
  const run = RUNS[0]!
  return (
    <div className={s.port}>
      <header className={s.stageHead}>
        <span className={s.stageTitle}>Port 6196</span>
        <span className={s.stageNote}>Listening since {run.since} ago</span>
      </header>
      <ol className={s.chain}>
        <li>
          <span className={s.chainBig}>:6196</span>
          <span className={s.canNote}>127.0.0.1, TCP</span>
        </li>
        <li>
          <span className={s.chainBig}>node</span>
          <span className={s.canNote}>pid 48121, vp dev</span>
        </li>
        <li>
          <span className={s.chainName}>{run.name}</span>
          <span className={s.canNote}>Started by althar’s task “{run.by}”</span>
        </li>
      </ol>
      <div className={s.canActs}>
        <Button size="small" trailingIcon="external">
          Open
        </Button>
        <Button size="small" icon="stop">
          Stop it
        </Button>
      </div>
    </div>
  )
}

export function Instruments({ props }: { props: HomeProps }) {
  useChats()
  const [open, setOpen] = useState<string | null>(null)
  const [moved, setMoved] = useState<string | null>(null)
  const chat = open === null ? undefined : chatStore.get(open)
  const start = (text: string) => {
    setMoved(null)
    setOpen(chatStore.start(text, 'claude-code', true).threadId)
  }

  if (chat !== undefined && chat.movedTo === undefined) {
    const kind = instrumentOf(chat.title)
    const say = (text: string) => chatStore.send(chat.threadId, text)
    return (
      <div className={s.open} data-instrument={kind ?? undefined}>
        <div className={s.chatColumn}>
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
        {kind !== null && (
          <div className={s.stage}>
            {kind === 'disk' && <DiskMap items={chat.items} onSay={say} />}
            {kind === 'load' && <LoadMap items={chat.items} onSay={say} />}
            {kind === 'port' && <PortCard />}
          </div>
        )}
      </div>
    )
  }

  const now = Date.now()
  const chats = chatStore.open()
  const free = ROOM.free
  return (
    <div className={s.rest}>
      <div className={s.horizon}>
        <Light height={0.5} />
      </div>
      <div className={s.column}>
        <header className={s.title}>
          <Icon name="computer" size={28} className={s.glyph} />
          <span>
            <Heading level={1} className={s.name}>
              {MACHINE.name}
            </Heading>
            <span className={s.facts}>
              {MACHINE.model}, {MACHINE.chip}, {MACHINE.memory}
            </span>
          </span>
        </header>
        <ChatComposer placeholder="Ask this Mac anything" onSend={start} className={s.composer} />

        <div className={s.gauges}>
          <button type="button" className={s.gauge} onClick={() => start(ASKS.room)}>
            <svg viewBox="-30 -30 60 60" className={s.gaugeArt} aria-hidden="true">
              <circle r={24} className={s.miniTrack} />
              <circle
                r={24}
                className={s.miniUsed}
                strokeDasharray={`${((ROOM.size - free) / ROOM.size) * 150.8} 150.8`}
                transform="rotate(-90)"
              />
            </svg>
            <span className={s.gaugeWords}>
              <span className={s.gaugeName}>Room</span>
              <span className={s.gaugeFigure}>{free} GB free</span>
              <span className={s.gaugeAsk}>
                See what can go <Icon name="arrow" size={12} />
              </span>
            </span>
          </button>
          <button type="button" className={s.gauge} onClick={() => start(ASKS.load)}>
            <svg viewBox="0 0 60 60" className={s.gaugeArt} aria-hidden="true">
              <circle cx={24} cy={26} r={18} className={s.miniDisc} />
              <circle cx={46} cy={20} r={10} className={s.miniDisc} />
              <circle cx={44} cy={42} r={7} className={s.miniDisc} />
              <circle cx={24} cy={50} r={4} className={s.miniDisc} />
            </svg>
            <span className={s.gaugeWords}>
              <span className={s.gaugeName}>Processors</span>
              <span className={s.gaugeFigure}>32% of 16 cores</span>
              <span className={s.gaugeAsk}>
                Why so busy <Icon name="arrow" size={12} />
              </span>
            </span>
          </button>
          <button type="button" className={s.gauge} onClick={() => start(ASKS.port)}>
            <span className={s.gaugePorts} aria-hidden="true">
              {RUNS.map((run) => (
                <span key={run.id}>{run.address.replace('localhost', '')}</span>
              ))}
            </span>
            <span className={s.gaugeWords}>
              <span className={s.gaugeName}>Listening</span>
              <span className={s.gaugeFigure}>{RUNS.length} servers</span>
              <span className={s.gaugeAsk}>
                What’s on 6196 <Icon name="arrow" size={12} />
              </span>
            </span>
          </button>
        </div>

        <Needs needs={props.needs ?? []} />

        {(chats.length > 0 || moved !== null) && (
          <section className={s.week} aria-labelledby="lab-week">
            <Heading level={2} id="lab-week" className={s.weekHead}>
              This week’s chats
            </Heading>
            <div className={s.cards}>
              {chats.map((one) => {
                const age = (now - new Date(one.latestAt).getTime()) / DAY_MS
                const left = Math.max(1, Math.ceil(KEEP_DAYS - age))
                return (
                  <button
                    key={one.threadId}
                    type="button"
                    className={s.card}
                    style={{ opacity: 1 - (age / KEEP_DAYS) * 0.6 }}
                    onClick={() => setOpen(one.threadId)}
                  >
                    <span className={s.cardTitle}>{one.title}</span>
                    <span className={s.cardWhen}>{ago(one.latestAt, new Date(now))}</span>
                    <span className={s.cardLeft}>
                      <span className={s.cardTime} style={{ width: `${(1 - age / KEEP_DAYS) * 100}%` }} />
                    </span>
                    <span className={s.cardNote}>{left === 1 ? 'Clears tomorrow' : `Clears in ${left} days`}</span>
                  </button>
                )
              })}
            </div>
            {moved !== null && <p className={s.moved}>{moved}</p>}
          </section>
        )}
      </div>
    </div>
  )
}
