import { type CSSProperties, type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

import { boxPlace, CommentBox } from '@althar/ui/browser'
import { Icon } from '@althar/ui/foundations'
import { Button, Segmented } from '@althar/ui/primitives'
import { ArtifactDrawing } from '@althar/ui/thread'

import type { Choice } from '../../../src/renderer/shared/models/models'
import { ModelChoice } from '../../../src/renderer/shared/models/ModelChoice'
import { agents, KILN } from '../data'
import { Design } from '../Design'
import { isTyping } from '../keys'
import { chosenOf, hidden, lab, makerOf, type Side, SIDES, useLab } from '../state'
import { bookingOf, CHOICE, FLAT } from '../takes'
import { numberOf, said, Who } from '../Who'
import p from './PartTakes.module.css'

/*
 * D: the arena is the size of what you point at. A part of a page that
 * already stands is pointed at and said to be flat; two models redo that part
 * alone, and the two flip in its place, the rest of the page never moving.
 * The one chosen is the page's next version. The other stays on the comment.
 */

const PART = '[data-part="booking"]'
interface Box {
  readonly x: number
  readonly y: number
  readonly width: number
  readonly height: number
}
type Shown = 'was' | Side

export function PartTakes({ version }: { version: number | null }) {
  const s = useLab()
  const ground = useRef<HTMLDivElement>(null)
  const [room, setRoom] = useState({ width: 0, height: 0 })
  useLayoutEffect(() => {
    const element = ground.current
    if (element === null) return
    const measure = () => setRoom({ width: element.clientWidth, height: element.clientHeight })
    measure()
    const watching = new ResizeObserver(measure)
    watching.observe(element)
    return () => watching.disconnect()
  }, [])
  const won = chosenOf(s)
  // Chosen, the page's v3 is that take; an older version looked at again is the page as it was.
  const shown: Shown =
    s.m < 2 ? 'was' : s.m === 2 ? (s.was ? 'was' : s.shown === 'two' ? 'two' : 'one') : version !== null && version < 3 ? 'was' : won
  const pages: ReadonlyArray<{ readonly key: Shown; readonly src: string }> = [
    { key: 'was', src: bookingOf('now') },
    ...SIDES.map((side) => ({ key: side, src: bookingOf(makerOf(s, side)) })),
  ]
  const [parts, setParts] = useState<Readonly<Partial<Record<Shown, Box>>>>({})
  const scale = room.width / 1280
  /** Where the part is on a page, followed as the page scrolls and its type loads; each page opens with it in view. */
  const follow = useCallback((key: Shown, inside: Document) => {
    const view = inside.defaultView
    const part = inside.querySelector(PART)
    if (view === null || part === null) return
    const measure = () => {
      const box = part.getBoundingClientRect()
      setParts((was) => ({ ...was, [key]: { x: box.x, y: box.y, width: box.width, height: box.height } }))
    }
    measure()
    view.addEventListener('scroll', measure, { passive: true })
    new (view as Window & typeof globalThis).ResizeObserver(measure).observe(part)
  }, [])
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (isTyping(event) || lab.get().m !== 2) return
      if (event.key === '0') lab.set({ was: true })
      if (event.key === '1') lab.set({ was: false, shown: 'one' })
      if (event.key === '2') lab.set({ was: false, shown: 'two' })
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  const raw = parts[shown]
  const at =
    raw === undefined || scale === 0 ? null : { x: raw.x * scale, y: raw.y * scale, width: raw.width * scale, height: raw.height * scale }
  return (
    <div ref={ground} className={p.ground}>
      {pages.map(({ key, src }) => (
        <div key={key} className={p.page} data-on={key === shown || undefined} inert={key !== shown}>
          <Design
            src={src}
            title={key === 'was' ? 'Booking page' : `Take ${numberOf(key)}`}
            scroll="part"
            onReady={(inside) => follow(key, inside)}
          />
        </div>
      ))}
      {at !== null && s.m === 0 && <Ask at={at} room={room} />}
      {at !== null && s.m === 1 && <Redrawing at={at} />}
      {at !== null && s.m === 2 && <Flip at={at} room={room} shown={shown} />}
      {at !== null && s.m >= 3 && shown !== 'was' && <Pin key={`${s.m}:${s.peek}`} at={at} />}
    </div>
  )
}

const over = (at: Box, pad = 0): CSSProperties => ({
  left: at.x - pad,
  top: at.y - pad,
  width: at.width + pad * 2,
  height: at.height + pad * 2,
})

/** The part pointed at, with what is wrong with it, and who takes it on: a comment, given to two. */
function Ask({ at, room }: { at: Box; room: { readonly width: number; readonly height: number } }) {
  const [picks, setPicks] = useState<Readonly<Record<Side, Choice>>>({ one: CHOICE.opus, two: CHOICE.sol })
  const [two, setTwo] = useState(true)
  return (
    <div className={p.ask}>
      <CommentBox
        at={at}
        room={room}
        n={1}
        element="section.booking"
        size="548 × 300"
        defaultValue={FLAT}
        onSubmit={() => lab.set({ m: 1 })}
        onCancel={() => {}}
        text={{ add: two ? 'Draw two' : 'Comment' }}
      />
      <div className={p.makers} style={askAt(at, room)}>
        <ModelChoice
          owner="One take"
          agents={agents}
          projectId={KILN}
          value={picks.one}
          onChange={(choice) => setPicks((was) => ({ ...was, one: choice }))}
        />
        {two ? (
          <ModelChoice
            owner="The other"
            agents={agents}
            projectId={KILN}
            value={picks.two}
            onChange={(choice) => setPicks((was) => ({ ...was, two: choice }))}
            onRemove={() => setTwo(false)}
          />
        ) : (
          <Button size="small" variant="quiet" onClick={() => setTwo(true)}>
            Another take
          </Button>
        )}
      </div>
    </div>
  )
}

/** Lined up with the part, or kept in by the page's right edge where that leaves a row of controls too little room. */
const ROW = 356
const across = (x: number, width: number): CSSProperties => (x + ROW > width ? { right: 8 } : { left: x })

/** The comment's box, as tall as the kit draws it, and the row of models on its far side from the part. */
const BOX = 118
const askAt = (at: Box, room: { readonly width: number; readonly height: number }): CSSProperties => {
  const box = boxPlace(at, room)
  return { ...across(box.x, room.width), top: box.y > at.y ? box.y + BOX + 6 : box.y - 44, minWidth: box.width }
}

/** Only the part is being redrawn: the rest of the page stays as it is. */
function Redrawing({ at }: { at: Box }) {
  return (
    <div className={p.redrawing} style={over(at, 10)}>
      <ArtifactDrawing scale="card" />
    </div>
  )
}

/** The takes, flipped in the part's own place, with the page as it was. */
function Flip({ at, room, shown }: { at: Box; room: { readonly width: number }; shown: Shown }) {
  const s = useLab()
  return (
    <>
      <span className={p.ring} style={over(at, 12)} aria-hidden="true" />
      <div className={p.flip} style={{ ...across(at.x - 12, room.width), top: at.y + at.height + 22 }}>
        <Segmented<Shown>
          label="Take"
          value={shown}
          onChange={(to) => lab.set(to === 'was' ? { was: true } : { was: false, shown: to })}
          options={[
            { value: 'was', label: 'Before', kbd: '0' },
            { value: 'one', label: hidden(s) ? '1' : said(s, 'one') },
            { value: 'two', label: hidden(s) ? '2' : said(s, 'two') },
          ]}
        />
        <Button size="small" variant="signal" disabled={shown === 'was'} onClick={() => shown !== 'was' && lab.choose(shown)}>
          {shown !== 'was' && hidden(s) ? `Choose ${said(s, shown)}` : 'Choose'}
        </Button>
      </div>
    </>
  )
}

/** The comment, answered: its pin on the part, and both takes on it. The one not chosen can still be put in. */
function Pin({ at }: { at: Box }) {
  const s = useLab()
  const [open, setOpen] = useState(s.m === 3 || s.peek)
  const won = chosenOf(s)
  return (
    <div className={p.pinned} style={{ left: Math.max(4, at.x - 36), top: at.y }}>
      <button type="button" className={p.pin} aria-expanded={open} aria-label="Comment 1" onClick={() => setOpen((was) => !was)}>
        1
      </button>
      {open && (
        <div className={p.card}>
          <p className={p.words}>{FLAT}</p>
          <div className={p.pair}>
            {SIDES.map((side) => (
              <Crop key={side} src={bookingOf(makerOf(s, side))} on={side === won} onPress={() => lab.set({ chosen: side })}>
                <Who s={s} side={side} strong={side === won} />
                {side === won && <Icon name="check" size={13} />}
              </Crop>
            ))}
          </div>
        </div>
      )}
    </div>
  )
}

const CROP = 208
/** A little of the page round it, so nothing of the part stands on the edge. */
const ROUND = 22

/** The part alone, out of its page, small. */
function Crop({ src, on, onPress, children }: { src: string; on: boolean; onPress: () => void; children: ReactNode }) {
  const [own, setOwn] = useState<Box | null>(null)
  const scale = own === null ? 0 : CROP / (own.width + ROUND * 2)
  return (
    <button type="button" className={p.crop} aria-pressed={on} onClick={onPress}>
      <span className={p.cropWell} style={{ width: CROP, height: own === null ? 110 : Math.min(150, (own.height + ROUND * 2) * scale) }}>
        <iframe
          title="The part"
          src={src}
          tabIndex={-1}
          scrolling="no"
          onLoad={(event) => {
            const part = event.currentTarget.contentDocument?.querySelector(PART)?.getBoundingClientRect()
            if (part !== undefined) setOwn({ x: part.x, y: part.y, width: part.width, height: part.height })
          }}
          style={{
            width: 1280,
            height: 1000,
            transform: `scale(${scale}) translate(${ROUND - (own?.x ?? 0)}px, ${ROUND - (own?.y ?? 0)}px)`,
          }}
        />
      </span>
      <span className={p.cropName}>{children}</span>
    </button>
  )
}
