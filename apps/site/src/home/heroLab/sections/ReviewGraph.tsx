import { BrandMark, Icon, Logo } from '@althar/ui/foundations'
import type { ModelInfo } from '@althar/ui/primitives'
import { type CSSProperties, useEffect, useState } from 'react'

import { useMedia } from '../../../lib/browser'
import { cx } from '../../../lib/cx'
import { CODEX, OPUS } from '../../bodies/kit/world'
import g from './ReviewGraph.module.css'

/*
 * PROTOTYPE (heroLab): one task's step graph, as the app draws it (its lanes,
 * its numbered cards, the lines between them), drawn again in the language
 * of the features' drawings: the dot ground, cards on a hairline, the step at
 * work lit, with the light under it moving to whichever step is at work, the
 * lines drawing themselves as each step hands on. It plays on its own clock
 * while it is in view and goes round again, as the features' drawings do:
 * the lead implements, the reviewer finds two things, the lead settles them,
 * the review passes and a draft pull request is yours. It starts where the
 * task does, with what you asked, in a lane of yours at the top, wired into
 * the first step. Its clock is the section's (useBeat), so what stands
 * beside it can keep time with it. Two tones: the paper's, and the night's;
 * its colours move from one to the other. On a phone it stands upright, a
 * step a row.
 */

export type GraphTone = 'light' | 'dark'

const ASKED = 'EU customers are seeing the wrong VAT rate on their invoice PDFs since Monday. Can you fix it?'

const LANES = [
  { id: 'lead', model: OPUS, lead: true },
  { id: 'reviewer', model: CODEX },
  { id: 'althar', model: null },
] as const

/** Each step, its lane by index, and the beats it starts and ends on. */
const STEPS = [
  { label: 'Implement', lane: 0, took: '21m', start: 1, end: 3 },
  { label: 'Review 1', lane: 1, took: '3m', outcome: '2 findings', warn: true, start: 4, end: 6 },
  { label: 'Settle', lane: 0, took: '8m', outcome: '2 settled', start: 7, end: 9 },
  { label: 'Review 2', lane: 1, took: '2m', outcome: 'Passed', start: 10, end: 11 },
  { label: 'Pull request', lane: 2, took: '9s', outcome: 'Draft #1214', start: 12, end: 13 },
] as const

const FINDINGS = [
  { at: 'vat.ts:42', what: 'The shop’s rate, not the customer’s' },
  { at: 'pdf.test.ts', what: 'No reverse-charge test' },
] as const

/** The last beat anything moves on, and how many beats a round takes before it goes round again. */
export const END = 13
const ROUND = 21
const BEAT = 780

type State = 'next' | 'now' | 'done'
const stateAt = (step: (typeof STEPS)[number], at: number): State => (at >= step.end ? 'done' : at >= step.start ? 'now' : 'next')

/** Where things go, in the drawing's ems: wide, the lanes across and the steps along, yours over them; upright, a step a row, each lane a step in. */
function layoutOf(upright: boolean) {
  if (upright) {
    const W = 30
    const card = { w: 19.5, h: 5.6 }
    const top = 8.4
    const place = (i: number) => ({ x: 1 + STEPS[i]!.lane * 4.75, y: top + i * 7.4 })
    return {
      W,
      H: top + STEPS.length * 7.4 - 0.6,
      card,
      place,
      gutter: 0,
      lanes: [] as number[],
      strip: top,
      ask: { x: 1, y: 0.4, h: 5.6 },
    }
  }
  const W = 86
  const card = { w: 12.4, h: 5.8 }
  const gutter = 14
  const strip = 5.6
  const lane = 8.4
  const lanes = LANES.map((_, i) => strip + lane * i + lane / 2)
  const place = (i: number) => ({ x: gutter + 1.6 + i * 14, y: lanes[STEPS[i]!.lane]! - card.h / 2 })
  return { W, H: strip + lane * 3, card, place, gutter, lanes, strip, lane, ask: { x: gutter + 1.6, y: 1.1, h: 3.2 } }
}

/** The line from one card to the next: out of its side and into the next's, wide; out of its foot and into the next's head, upright. */
function lineOf(a: { x: number; y: number }, b: { x: number; y: number }, card: { w: number; h: number }, upright: boolean) {
  const r = 0.9
  if (upright) {
    const x1 = a.x + 2.2
    const y1 = a.y + card.h
    const x2 = b.x + 2.2
    const y2 = b.y
    const ym = (y1 + y2) / 2
    if (Math.abs(x2 - x1) < 0.01) return `M${x1} ${y1} V${y2}`
    const s = Math.sign(x2 - x1)
    return `M${x1} ${y1} V${ym - r} Q${x1} ${ym} ${x1 + s * r} ${ym} H${x2 - s * r} Q${x2} ${ym} ${x2} ${ym + r} V${y2}`
  }
  const x1 = a.x + card.w
  const y1 = a.y + card.h / 2
  const x2 = b.x
  const y2 = b.y + card.h / 2
  const xm = (x1 + x2) / 2
  if (Math.abs(y2 - y1) < 0.01) return `M${x1} ${y1} H${x2}`
  const s = Math.sign(y2 - y1)
  return `M${x1} ${y1} H${xm - r} Q${xm} ${y1} ${xm} ${y1 + s * r} V${y2 - s * r} Q${xm} ${y2} ${xm + r} ${y2} H${x2}`
}

/** The beat it's on: counting while `box` is in view, round and round; the end at once where motion is reduced. The section's clock, the graph's and what keeps time with it. */
export function useBeat(box: React.RefObject<Element | null>) {
  const [t, setT] = useState(0)
  const [on, setOn] = useState(false)
  const [still, setStill] = useState(false)
  useEffect(() => {
    const el = box.current
    if (!el) return
    const media = window.matchMedia('(prefers-reduced-motion: reduce)')
    const io = new IntersectionObserver(
      ([e]) => {
        setStill(media.matches)
        setOn(Boolean(e?.isIntersecting))
      },
      { threshold: 0.25 },
    )
    io.observe(el)
    return () => io.disconnect()
  }, [box])
  useEffect(() => {
    if (!on || still) return
    const every = window.setInterval(() => setT((n) => n + 1), BEAT)
    return () => window.clearInterval(every)
  }, [on, still])
  return still ? END : t % ROUND
}

const em = (n: number) => `${n}em`

/** Who works a lane or a step: the model's mark and name, sized by the drawing; Althar its own mark. */
function Who({ model, short }: { model: ModelInfo | null; short?: boolean }) {
  return (
    <span className={g.who}>
      {model ? model.mark && <BrandMark brand={model.mark} size={16} /> : <Logo size={16} />}
      {model ? (short ? model.short : model.name) : 'Althar'}
    </span>
  )
}

/** `at`: the beat it's on, from the section's clock (useBeat). */
export function ReviewGraph({ tone, at, className }: { tone: GraphTone; at: number; className?: string }) {
  const upright = useMedia('(max-width: 699px)')
  const L = layoutOf(upright)
  const places = STEPS.map((_, i) => L.place(i))
  const states = STEPS.map((step) => stateAt(step, at))
  const working = states.indexOf('now')
  const glowAt = places[working === -1 ? Math.max(0, states.lastIndexOf('done')) : working]!
  const found = states[1] === 'done'
  const settled = states[2] === 'done'
  const yours = states[4] === 'done'
  const askLine = `M${places[0]!.x + 2.2} ${L.ask.y + L.ask.h} V${places[0]!.y}`
  return (
    <div
      className={cx(g.box, className)}
      data-tone={tone}
      data-upright={upright || undefined}
      style={{ aspectRatio: `${L.W} / ${L.H}`, '--W': L.W } as CSSProperties}
      role="img"
      aria-label="A task’s step graph in Althar: Claude Opus 5.5 implements a fix for the wrong VAT rate, GPT-6.1 Sol reviews it and finds two things, Opus settles both, the second review passes, and Althar opens a draft pull request for you."
    >
      <div className={g.stage} aria-hidden="true">
        {/* Where the graph starts: what you asked, in your lane over the agents', wired into the first step. */}
        <p className={g.ask} style={{ left: em(L.ask.x), top: em(L.ask.y), minHeight: em(L.ask.h), maxWidth: em(L.W - L.ask.x - 1) }}>
          {upright && (
            <span className={g.askWho}>
              <i className={g.you}>
                <Icon name="person" size={12} />
              </i>
              You
            </span>
          )}
          <span className={g.askText}>{ASKED}</span>
        </p>
        {!upright && (
          <div className={g.gutter} style={{ width: em(L.gutter) }}>
            <div className={g.lane} style={{ top: em(L.ask.y + L.ask.h / 2 - 0.75) }}>
              <span className={g.who}>
                <i className={g.you}>
                  <Icon name="person" size={12} />
                </i>
                You
              </span>
            </div>
            {LANES.map((lane, i) => (
              <div key={lane.id} className={g.lane} style={{ top: em(L.lanes[i]! - 1.4) }}>
                <Who model={lane.model} />
                {'lead' in lane && <small>lead</small>}
              </div>
            ))}
          </div>
        )}
        {!upright && <span className={g.bands} style={{ left: em(L.gutter), top: em(L.strip), '--lane': em(8.4) } as CSSProperties} />}
        <span
          className={g.glow}
          data-on={working !== -1 || yours || undefined}
          style={{ left: em(glowAt.x + L.card.w / 2), top: em(glowAt.y + L.card.h / 2) }}
        />
        <svg className={g.lines} viewBox={`0 0 ${L.W} ${L.H}`} preserveAspectRatio="none">
          {/* From what you asked down into the first step. */}
          <path className={g.track} d={askLine} />
          <path className={g.drawn} d={askLine} pathLength={1} data-on={states[0] !== 'next' || undefined} />
          {places.slice(1).map((b, i) => {
            const d = lineOf(places[i]!, b, L.card, upright)
            const drawn = states[i] === 'done'
            const into = states[i + 1] === 'now'
            return (
              <g key={i}>
                <path className={g.track} d={d} />
                <path className={g.drawn} d={d} pathLength={1} data-on={drawn || undefined} />
                {into && (
                  <circle className={g.packet} r={0.32}>
                    <animateMotion dur="1.4s" repeatCount="indefinite" path={d} />
                  </circle>
                )}
              </g>
            )
          })}
        </svg>
        {STEPS.map((step, i) => {
          const st = states[i]!
          const p = places[i]!
          const lane = LANES[step.lane]!
          return (
            <div
              key={step.label}
              className={g.card}
              data-state={st}
              style={{ left: em(p.x), top: em(p.y), width: em(L.card.w), height: em(L.card.h) }}
            >
              <p className={g.top}>
                <span className={g.no}>{String(i + 1).padStart(2, '0')}</span>
                {st === 'done' ? <i className={g.check} /> : st === 'now' ? <i className={g.spin} /> : <i className={g.wait} />}
                <span className={g.corner}>{st === 'done' ? step.took : st}</span>
              </p>
              <b className={g.label}>{step.label}</b>
              <p className={g.foot}>
                <Who model={lane.model} short />
                {'outcome' in step && (
                  <span className={g.outcome} data-on={st === 'done' || undefined} data-warn={('warn' in step && step.warn) || undefined}>
                    {step.outcome}
                  </span>
                )}
              </p>
              {i === 4 && (
                <span className={g.yours} data-on={yours || undefined}>
                  Ready for you
                </span>
              )}
            </div>
          )
        })}
        {!upright && (
          <ul className={g.findings} style={{ left: em(places[1]!.x), top: em(places[1]!.y + L.card.h + 0.9), width: em(L.card.w + 2) }}>
            {FINDINGS.map((f, i) => (
              <li key={f.at} data-on={found || undefined} data-settled={settled || undefined} style={{ '--i': i } as CSSProperties}>
                <i />
                <code>{f.at}</code>
                <span>{settled ? 'Fixed' : f.what}</span>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  )
}
