import { CommentChip, Composer, type ComposerComment } from '@althar/ui/composer'
import { Model } from '@althar/ui/primitives'
import { CanvasLine, CanvasPanel, ThreadShellProvider } from '@althar/ui/thread'
import { type CSSProperties, useRef } from 'react'

import { cx } from '../../../lib/cx'
import { useLoop } from '../../bodies/kit/loop'
import { typed, typing } from '../../bodies/kit/Typing'
import { OPUS } from '../../bodies/kit/world'
import { Cursor, Floor } from './Board'
import p from './Point.module.css'

/*
 * PROTOTYPE (heroLab): the design section, B, Point: the app's own canvas
 * panel standing on the canvas's floor, Tally's Payouts launch page on it as
 * the lead drew it, and one comment played through as the app takes it, on
 * its own clock while it's in view: you point at the headline and it's
 * outlined; you pin a note to it, and it waits in the composer as a chip;
 * you send it with a line of your own; the agent comes to the page, and v2
 * is drawn, the headline larger and heavier, the line under it shorter, the
 * pin answered, and what it said lands by the composer. Then it fades and
 * starts over.
 */

const none = () => {}
const CANVAS = { canvasId: 'cnv_payouts', name: 'payouts-launch', title: 'Payouts launch page', kind: 'html' } as const

const NOTE = 'Bigger, bolder. It should be the first thing you read.'
const SAY = 'Bigger, bolder headline.'
const DONE = 'Done. The headline is set larger and heavier, and the line under it is shorter.'

/** The story's moments, in ms. */
const AIM = 600
const OUTLINE = 1300
const PIN = 1900
const TYPE = 2050
const CHIP = TYPE + typing(NOTE, 42) + 350
const SAY_FROM = CHIP + 250
const TO_SEND = SAY_FROM + typing(SAY, 40) + 150
const SENT = TO_SEND + 850
const AGENT = SENT + 300
const V2 = AGENT + 800
const REPLY = V2 + 450
const ANSWERED = REPLY + 500
const LENGTH = ANSWERED + 2400

const COMMENT: ComposerComment = {
  id: 'c1',
  n: 1,
  note: NOTE,
  place: 'h1',
  facts: [
    { label: 'Element', value: 'h1', kind: 'code' },
    { label: 'Words', value: 'Payouts in forty seconds.', kind: 'quote' },
  ],
}

/** Tally's Payouts launch page, as the lead drew it: v1, and v2 with the headline larger and heavier. */
function Payouts({
  v,
  aimed,
  pinned,
  typedNote,
  answered,
}: {
  v: 1 | 2
  aimed: boolean
  pinned: boolean
  typedNote: string | null
  answered: boolean
}) {
  return (
    <div className={p.page} data-v={v}>
      <header className={p.nav}>
        <span className={p.logo}>
          <i />
          tally
        </span>
        <span className={p.links}>
          <span>Payouts</span>
          <span>Pricing</span>
          <span>Docs</span>
        </span>
        <span className={p.signin}>Sign in</span>
      </header>
      <div className={p.hero}>
        <div className={p.words}>
          <span className={p.tag}>
            <b>New</b>
            Payouts, in 40 countries
          </span>
          <div className={p.aim} data-aimed={aimed || undefined}>
            <h3 className={p.h1}>Payouts in forty seconds.</h3>
            <span className={p.what}>h1</span>
            {pinned && (
              <span className={p.pin} data-answered={answered || undefined}>
                {answered ? (
                  <svg viewBox="0 0 12 12">
                    <path d="m2.8 6.3 2.2 2.2 4.4-4.8" />
                  </svg>
                ) : (
                  1
                )}
              </span>
            )}
            {typedNote !== null && (
              <span className={p.say}>
                <span className={p.sayWho}>You</span>
                <span className={p.sayText}>
                  {typedNote}
                  <i />
                </span>
                <span className={p.add}>Add to message</span>
              </span>
            )}
          </div>
          <p className={p.sub}>
            {v === 1
              ? 'Pay anyone, anywhere, from one balance. The money lands while they’re still on the call.'
              : 'The money lands while they’re still on the call.'}
          </p>
          <span className={p.buttons}>
            <span className={p.go}>Get started</span>
            <span className={p.see}>See pricing</span>
          </span>
        </div>
        <div className={p.side}>
          <span className={p.glow} />
          <span className={p.card}>
            <span className={p.cardTop}>
              Arriving today <b>On time</b>
            </span>
            <b className={p.sum}>€12,480.00</b>
            <span className={p.bars}>
              {[38, 52, 44, 60, 56, 70, 64, 86].map((h, i) => (
                <i key={i} style={{ '--h': `${h}%` } as CSSProperties} />
              ))}
            </span>
            <span className={p.cardFoot}>
              From Northwind <span>14:02</span>
            </span>
          </span>
          <span className={p.toast}>
            <i />
            <span>
              Paid out to Halyard
              <small>38 seconds</small>
            </span>
          </span>
        </div>
      </div>
      <footer className={p.paid}>
        <span>Paying out with Tally</span>
        <b>Northwind</b>
        <b>Halyard</b>
        <b>Meridian</b>
        <b>Lantern</b>
        <b>Ledger</b>
      </footer>
    </div>
  )
}

export function Point() {
  const box = useRef<HTMLDivElement>(null)
  const ms = useLoop(box, LENGTH, LENGTH, true, 50)
  const v = ms >= V2 ? 2 : 1
  const you = ms >= TO_SEND ? 'send' : ms >= AIM ? 'aim' : 'rest'
  const agent = ms >= AGENT + 100 ? 'aim' : ms >= AGENT ? 'rest' : 'away'
  const pressing = (ms >= PIN - 220 && ms < PIN + 80) || (ms >= SENT - 260 && ms < SENT)
  const typing_ = ms >= TYPE && ms < CHIP ? typed(NOTE, ms, TYPE, 42) : null
  const waiting = ms >= CHIP && ms < SENT
  const value = ms >= SENT ? '' : typed(SAY, ms, SAY_FROM, 40)
  return (
    <div ref={box} className={p.stage}>
      <Floor className={p.floor} />
      <div className={p.scene} data-fade="" data-you={you} data-agent={agent} data-press={pressing || undefined}>
        <ThreadShellProvider value={{ openCanvas: none, openedCanvas: CANVAS.canvasId }}>
          <div className={p.panel}>
            <CanvasPanel
              name={CANVAS.name}
              title={CANVAS.title}
              version={v}
              latest={v}
              onVersion={none}
              onComment={none}
              onClose={none}
              fill
            >
              <Payouts v={v} aimed={ms >= OUTLINE && ms < CHIP} pinned={ms >= PIN} typedNote={typing_} answered={ms >= ANSWERED} />
            </CanvasPanel>
          </div>
          <div className={cx(p.said, p.first)}>
            <span className={p.who}>
              <Model model={OPUS} short />
            </span>
            <p>Here it is: the speed in the headline, and today’s payout on a card.</p>
            <CanvasLine canvas={{ ...CANVAS, version: 1 }} action="published" note="Lead with how fast the money lands" />
          </div>
          <div className={cx(p.said, p.second)} data-on={ms >= REPLY || undefined}>
            <span className={p.who}>
              <Model model={OPUS} short />
            </span>
            <p>{ms >= REPLY ? typed(DONE, ms, REPLY, 70) : ''}</p>
            {ms >= ANSWERED && <CanvasLine canvas={{ ...CANVAS, version: 2 }} action="published" note="Bigger, bolder headline" />}
          </div>
          <div className={p.composer} data-sent={(ms >= SENT && ms < SENT + 400) || undefined}>
            <Composer
              value={value}
              onChange={none}
              onSubmit={none}
              placeholder="Tell the lead"
              picker={<Model model={OPUS} short />}
              above={waiting ? <CommentChip comment={COMMENT} /> : undefined}
            />
          </div>
        </ThreadShellProvider>
        <Cursor who="you" className={p.you} />
        <Cursor who="agent" className={p.agent} />
      </div>
    </div>
  )
}
