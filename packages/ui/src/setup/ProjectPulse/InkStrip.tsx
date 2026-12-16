import { RadioGroup } from 'radix-ui'
import { useEffect, useEffectEvent, useState } from 'react'

import type { ProjectInk } from '../../foundations/ProjectMark/drawing'
import { cssVars } from '../../lib/dom/cssVars'
import { reducedMotion } from '../../lib/motion/motion'
import { Button } from '../../primitives/Button/Button'
import { Tooltip } from '../../primitives/HoverCard/HoverCard'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { INK_WHEEL } from './pulse'
import s from './InkStrip.module.css'

/*
 * A project's inks as a strip that turns under a notch, the chosen one always in it: a press on a dot or a step turns
 * the strip the shorter way to it, and Surprise me rolls it the long way, a whole turn and more, slowing as it lands on
 * an ink the project didn't have. The strip is the wheel four times over, so there are inks either side of every one
 * and room for a roll; once still, it steps back into the second wheel unseen. Only the second wheel's dots are the
 * radio group (one stop in the tab order, arrows move and choose); the others are for the pointer alone. With motion
 * reduced nothing turns: a roll picks at once.
 */

export interface InkStripText {
  colour: string
  inks: Record<ProjectInk, string>
  whose: (ink: string, project: string) => string
  before: string
  after: string
  surprise: string
}

/** How far apart the dots are, in pixels. */
const STEP = 36
const ROUND = INK_WHEEL.length
/** The wheel four times over: inks either side of every one, and room for a roll's whole turn and more. */
const COPIES = 4
/** A roll's length, as the strip's CSS has it, and a little over: where its end isn't heard, it lands by then. */
const ROLL_LATE = 1400 + 250

/** The copy of ink `at` nearest the strip's place: where a turn the shorter way goes. */
const nearest = (at: number, place: number) =>
  Array.from({ length: COPIES }, (_, copy) => at + copy * ROUND).reduce((best, one) =>
    Math.abs(one - place) < Math.abs(best - place) ? one : best,
  )

/** Where the strip stands, by dots from its start, as it follows the ink chosen at `at`, and rolls. */
function useStrip(at: number) {
  const [place, setPlace] = useState(at + ROUND)
  const [was, setWas] = useState(at)
  const [snap, setSnap] = useState(false)
  const [roll, setRoll] = useState<{ readonly land: () => void } | null>(null)
  // A new ink chosen turns the strip to it, unless a roll is under way, which lands where it lands first.
  if (was !== at) {
    setWas(at)
    if (roll === null) setPlace(reducedMotion() ? at + ROUND : nearest(at, place))
  }
  useEffect(() => {
    if (!snap) return
    const frame = requestAnimationFrame(() => setSnap(false))
    return () => cancelAnimationFrame(frame)
  }, [snap])
  /** Once still: a roll lands, and the strip steps back into the second wheel, or turns on where another ink was chosen meanwhile. */
  const settle = () => {
    if (roll !== null) {
      setRoll(null)
      roll.land()
    }
    if (place % ROUND !== at) return setPlace(nearest(at, place))
    if (place >= ROUND && place < 2 * ROUND) return
    setSnap(true)
    setPlace(at + ROUND)
  }
  const late = useEffectEvent(settle)
  useEffect(() => {
    if (roll === null) return
    const timer = setTimeout(late, ROLL_LATE)
    return () => clearTimeout(timer)
  }, [roll])
  /** Turns to the ink at `to` the long way, and lands it once still. */
  const spin = (to: number, land: () => void) => {
    const ahead = to + 2 * ROUND - place >= ROUND * 0.75 ? to + 2 * ROUND : to + 3 * ROUND
    setRoll({ land })
    setPlace(Math.min(ahead, COPIES * ROUND - 1))
  }
  return { place, snap, rolling: roll !== null, settle, spin }
}

export interface InkStripProps {
  value: ProjectInk
  taken: Partial<Record<ProjectInk, string>>
  /** An ink chosen: by a dot, a step, or a roll as it starts. */
  onPick: (ink: ProjectInk) => void
  /** An ink pointed at, or none. */
  onPoint: (ink: ProjectInk | null) => void
  /** A roll starts, from the ink it had. */
  onRoll: (from: ProjectInk) => void
  /** The roll lands. */
  onLand: () => void
  text: InkStripText
}

export function InkStrip({ value, taken, onPick, onPoint, onRoll, onLand, text: t }: InkStripProps) {
  const at = Math.max(0, INK_WHEEL.indexOf(value))
  const strip = useStrip(at)
  // How many rolls have landed: the notch ticks at each, two names so the next one plays again.
  const [landed, setLanded] = useState(0)
  const step = (by: number) => onPick(INK_WHEEL[(at + by + ROUND) % ROUND] ?? value)
  const roll = () => {
    if (strip.rolling) return
    const others = INK_WHEEL.filter((one) => one !== value)
    const to = others[Math.floor(Math.random() * others.length)] ?? value
    // Kept at once; only the strip and the stage wait for it to land.
    if (!reducedMotion()) {
      onRoll(value)
      strip.spin(INK_WHEEL.indexOf(to), () => {
        setLanded((n) => n + 1)
        onLand()
      })
    }
    onPick(to)
  }
  const labelOf = (ink: ProjectInk) => {
    const whose = taken[ink]
    return whose === undefined ? t.inks[ink] : t.whose(t.inks[ink], whose)
  }
  const point = (ink: ProjectInk) => ({ onPointerEnter: () => onPoint(ink), onPointerLeave: () => onPoint(null) })
  const dot = (ink: ProjectInk, copy: number) => {
    const look = {
      className: s.dot,
      style: cssVars({ '--swatch': `var(--project-${ink})` }),
      'data-taken': taken[ink] === undefined ? undefined : '',
      ...point(ink),
    }
    return copy === 1 ? (
      <Tooltip key={ink} label={labelOf(ink)}>
        <RadioGroup.Item value={ink} aria-label={labelOf(ink)} {...look} />
      </Tooltip>
    ) : (
      <button key={`${copy}-${ink}`} type="button" tabIndex={-1} aria-hidden="true" onClick={() => onPick(ink)} {...look} />
    )
  }
  return (
    <div className={s.strip}>
      <IconButton icon="chevronL" size="small" label={t.before} className={s.step} onClick={() => step(-1)} />
      <div className={s.window}>
        <span className={s.notch} aria-hidden="true" data-landed={landed === 0 ? undefined : landed % 2 === 1 ? 'odd' : 'even'} />
        <RadioGroup.Root
          aria-label={t.colour}
          value={value}
          onValueChange={(next) => {
            const picked = INK_WHEEL.find((one) => one === next)
            if (picked !== undefined && picked !== value) onPick(picked)
          }}
          orientation="horizontal"
          loop
          className={s.track}
          data-snap={strip.snap || undefined}
          data-rolling={strip.rolling || undefined}
          style={{ transform: `translateX(${-(strip.place * STEP + STEP / 2)}px)` }}
          onTransitionEnd={(event) => {
            if (event.target === event.currentTarget) strip.settle()
          }}
        >
          {Array.from({ length: COPIES }, (_, copy) => INK_WHEEL.map((ink) => dot(ink, copy)))}
        </RadioGroup.Root>
      </div>
      <IconButton icon="chevron" size="small" label={t.after} className={s.step} onClick={() => step(1)} />
      <Button variant="quiet" size="small" icon="reload" className={s.surprise} onClick={roll}>
        {t.surprise}
      </Button>
    </div>
  )
}
