import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { reducedMotion } from '../../lib/motion/motion'
import s from './Ideas.module.css'

/*
 * Something to ask, over the home's composer: the end of a sentence that
 * starts "Ask Althar to", from a pool the consumer gives. One is picked as
 * it is first drawn; now and again, while nothing is written, the window is
 * in front and no field is in use, the next morphs in: the words both share
 * glide to where they stand in it, the rest dissolve where they stood, and
 * its own come in out of a blur, one after another. A new pool (a place
 * picked for what is asked) picks again from the same draw, and morphs.
 * Pressed, it hands the idea to the consumer, which puts it in the composer.
 *
 * With motion reduced nothing glides or blurs: what goes fades, and what
 * comes fades in.
 */

export interface IdeasText {
  /** What every idea finishes: the sentence's start. */
  lead: string
}

export const ideasText: IdeasText = { lead: 'Ask Althar to' }

/** How long an idea stands before the next morphs in, in ms. */
export const IDEAS_EVERY = 24_000

export type IdeasProps = RootProps<
  'div',
  {
    /** The pool: each idea the end of the sentence, starting lower-case ("free up space on this Mac"). */
    ideas: readonly string[]
    /** Nothing is written: only then does the next come in. */
    resting: boolean
    /** How long each stands, in ms. */
    every?: number
    /** Which idea is first, by its place in the pool; without it, one at random each time it is drawn. */
    start?: number
    /** The sentence pressed, with its idea. Without it, it is only read. */
    onTake?: (idea: string) => void
    text?: Partial<IdeasText>
  }
>

/** An idea's draw for its place in a pool of `size`: the middle of its share, so a pool of another size picks near it. */
const drawOf = (index: number, size: number) => ((((index % size) + size) % size) + 0.5) / size

/** Where a draw falls in a pool of `size`. */
const placeOf = (draw: number, size: number) => Math.min(size - 1, Math.floor(draw * size))

/** Another idea's draw than the one at `draw`, at random: never the same twice in a row. */
const nextAfter = (draw: number, size: number) => {
  const now = placeOf(draw, size)
  const other = Math.floor(Math.random() * (size - 1))
  return drawOf(other >= now ? other + 1 : other, size)
}

/** A word's glide to where it stands now: long, settling as a spring does, once what goes has mostly gone. */
const GLIDE = { duration: 1000, delay: 110, easing: 'cubic-bezier(0.32, 0.72, 0, 1)', fill: 'backwards' as const }
/** Each new word, out of a blur, after the one before it. */
const ENTER = { duration: 820, delay: 280, after: 45 }
/** What the next doesn't share, dissolving where it stood. */
const LEAVE = { duration: 340, easing: 'cubic-bezier(0.4, 0, 0.8, 0.4)' }

interface Word {
  readonly key: string
  readonly text: string
  /** Of the sentence's start, which every idea shares. */
  readonly lead: boolean
}

/** The sentence's words, each keyed by itself and how often it came before: a word two ideas share keeps its key, and glides. */
const wordsOf = (lead: string, idea: string): Word[] => {
  const seen = new Map<string, number>()
  const word = (text: string, isLead: boolean): Word => {
    const id = `${isLead ? 'a' : 'i'}:${text}`
    const n = seen.get(id) ?? 0
    seen.set(id, n + 1)
    return { key: `${id}#${n}`, text, lead: isLead }
  }
  const split = (words: string) => words.split(' ').filter((one) => one !== '')
  return [...split(lead).map((one) => word(one, true)), ...split(idea).map((one) => word(one, false))]
}

interface Laid {
  readonly x: number
  readonly y: number
  readonly text: string
  readonly lead: boolean
}

interface Layout {
  /** Where the line itself stands, which moves as it grows or loses a line. */
  readonly x: number
  readonly y: number
  readonly words: ReadonlyMap<string, Laid>
}

/** Where each word stands in the line as laid out, not as drawn mid-glide, and the line where it is, whatever the scroll. */
const layOut = (line: HTMLElement): Layout => {
  const words = new Map<string, Laid>()
  for (const node of line.querySelectorAll<HTMLElement>('[data-word]')) {
    words.set(node.dataset.word ?? '', {
      x: node.offsetLeft,
      y: node.offsetTop,
      text: node.textContent ?? '',
      lead: node.dataset.lead === '',
    })
  }
  return { x: line.offsetLeft, y: line.offsetTop, words }
}

const canAnimate = (element: HTMLElement) => typeof element.animate === 'function'

export function Ideas({ ideas, resting, every = IDEAS_EVERY, start, onTake, text, className, ...rest }: IdeasProps) {
  const t = { ...ideasText, ...text }
  const size = ideas.length
  const [draw, setDraw] = useState(() => (start === undefined || size === 0 ? Math.random() : drawOf(start, size)))
  const idea = size === 0 ? undefined : ideas[placeOf(draw, size)]
  const line = useRef<HTMLElement>(null)
  const gone = useRef<HTMLSpanElement>(null)
  const laid = useRef<Layout | null>(null)
  // The line is a button or, with nothing to take it, words: one ref for either.
  const setLine = useCallback((node: HTMLElement | null) => void (line.current = node), [])

  // The next, while nothing is written, the window is in front and no field is in use.
  useEffect(() => {
    if (!resting || size < 2) return
    const turn = window.setInterval(() => {
      if (document.hidden || document.activeElement instanceof HTMLTextAreaElement) return
      setDraw((now) => nextAfter(now, size))
    }, every)
    return () => window.clearInterval(turn)
  }, [resting, size, every])

  // The morph, from where the words stood to where they stand now.
  useLayoutEffect(() => {
    const box = line.current
    const layer = gone.current
    if (!box || !layer) return
    const before = laid.current
    const after = layOut(box)
    laid.current = after
    if (before === null) return
    const still = reducedMotion()
    // Where the words stood, from where the line stands now.
    const by = { x: before.x - after.x, y: before.y - after.y }
    let entering = 0
    for (const node of box.querySelectorAll<HTMLElement>('[data-word]')) {
      if (!canAnimate(node)) continue
      const was = before.words.get(node.dataset.word ?? '')
      if (was === undefined) {
        node.animate(
          still
            ? [{ opacity: 0 }, { opacity: 1 }]
            : [
                { opacity: 0, filter: 'blur(10px)', transform: 'translateY(0.2em) scale(0.94)' },
                { opacity: 1, filter: 'blur(0)', transform: 'none' },
              ],
          { duration: ENTER.duration, delay: ENTER.delay + entering * ENTER.after, easing: GLIDE.easing, fill: 'backwards' },
        )
        entering += 1
        continue
      }
      if (still) continue
      const dx = was.x + by.x - node.offsetLeft
      const dy = was.y + by.y - node.offsetTop
      if (dx !== 0 || dy !== 0) node.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }], GLIDE)
    }
    // What the next doesn't share dissolves where it stood.
    for (const [key, was] of before.words) {
      if (after.words.has(key)) continue
      const ghost = document.createElement('span')
      if (!canAnimate(ghost)) continue
      ghost.className = cx(s.ghost, was.lead && s.lead)
      ghost.textContent = was.text
      ghost.style.left = `${was.x + by.x}px`
      ghost.style.top = `${was.y + by.y}px`
      layer.append(ghost)
      const leaving = ghost.animate(
        still
          ? [{ opacity: 1 }, { opacity: 0 }]
          : [
              { opacity: 1, filter: 'blur(0)', transform: 'none' },
              { opacity: 0, filter: 'blur(10px)', transform: 'translateY(-0.16em) scale(0.96)' },
            ],
        { duration: LEAVE.duration, easing: LEAVE.easing, fill: 'forwards' },
      )
      leaving.onfinish = () => ghost.remove()
      leaving.oncancel = () => ghost.remove()
    }
  }, [idea])

  // Laid out again when the width moves the words.
  useEffect(() => {
    const box = line.current
    if (!box) return
    const watch = new ResizeObserver(() => void (laid.current = layOut(box)))
    watch.observe(box)
    return () => watch.disconnect()
  }, [])

  if (idea === undefined) return null
  const words = (
    <>
      {wordsOf(t.lead, idea).map((word, i) => (
        <span key={word.key}>
          {i > 0 && ' '}
          <span data-word={word.key} data-lead={word.lead ? '' : undefined} className={cx(s.word, word.lead && s.lead)}>
            {word.text}
          </span>
        </span>
      ))}
      <span ref={gone} className={s.gone} aria-hidden="true" />
    </>
  )
  return (
    <div className={cx(s.ideas, className)} {...rest}>
      {onTake === undefined ? (
        <p ref={setLine} className={s.line}>
          {words}
        </p>
      ) : (
        <button
          ref={setLine}
          type="button"
          className={cx(s.line, s.pressable)}
          // The sentence whole: its words are drawn apart, each to glide on its own.
          aria-label={`${t.lead} ${idea}`}
          onClick={() => onTake(idea)}
        >
          {words}
        </button>
      )}
    </div>
  )
}
