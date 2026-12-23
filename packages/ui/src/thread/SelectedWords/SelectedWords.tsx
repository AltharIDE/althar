import { type RefObject, useEffect, useEffectEvent, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { type Words, words } from '@althar/words'

import { cx } from '../../lib/dom/cx'
import { scrollerOf } from '../../lib/dom/scroller'
import { Button } from '../../primitives/Button/Button'
import { wordsSelected } from './selected'
import s from './SelectedWords.module.css'

export type SelectedWordsText = Words['kit']['thread']['selectedWords']

export const selectedWordsText: SelectedWordsText = words.kit.thread.selectedWords

/** The key that quotes the words selected, while nothing is being typed: the same on every system. */
export const QUOTE_KEY = 'q'

export interface SelectedWordsProps {
  /** The conversation whose agents' words count: what is selected anywhere else offers nothing. */
  within: RefObject<HTMLElement | null>
  /** Puts the words in the conversation's composer, quoted. Q does too, while they are selected. Without it, no Quote. */
  onQuote?: (words: string) => void
  /** Starts an aside about them, as the coordinator's conversation does. Without it, no Ask in an aside. */
  onAsk?: (words: string) => void
  text?: Partial<SelectedWordsText>
}

/** How far under the top of what shows of the conversation the buttons stay, where the words selected start above it. */
const ROOM = 40

/** Whether a key is for something else: the person typing, in a field or anything written in, or a dialog or menu open. */
const typing = (target: EventTarget | null) =>
  target instanceof HTMLElement &&
  (target.isContentEditable ||
    target.closest('input, textarea, select, [role="textbox"], [role="dialog"], [role="menu"], [role="listbox"]') !== null)

/**
 * What shows of the conversation around words in it, top to bottom: its own box, inside each box that scrolls them,
 * the nearest first (its thread's, and one in a message). A conversation with no height of its own shows the window's.
 */
const sightOf = (root: Element, words: Node) => {
  const own = root.getBoundingClientRect()
  let top = own.height > 0 ? own.top : 0
  let bottom = own.height > 0 ? own.bottom : window.innerHeight
  for (let box = scrollerOf(words); box !== null; box = scrollerOf(box)) {
    const rect = box.getBoundingClientRect()
    top = Math.max(top, rect.top)
    bottom = Math.min(bottom, rect.bottom)
  }
  return { top, bottom }
}

/**
 * Words an agent said, selected in a conversation (`wordsSelected`): what
 * can be done with them, in a small sheet over them that grows from them.
 * Quote, where the conversation has a composer to put them in, and Ask in
 * an aside, in the coordinator's. Pressed, the selection goes, and what was
 * done with them shows where it was done. Q quotes them from the keyboard.
 * The sheet follows them as the conversation scrolls, and stays under the
 * top of what shows of it while they start above it; it goes once they are
 * out of sight. The words are read as the selection settles, never as it
 * scrolls, which only moves the sheet.
 */
export function SelectedWords({ within, onQuote, onAsk, text }: SelectedWordsProps) {
  const t = { ...selectedWordsText, ...text }
  const [at, setAt] = useState<{ readonly x: number; readonly y: number } | null>(null)
  // The words selected, as they were read once the selection settled: none where it holds none of an agent's here.
  const picked = useRef<string | null>(null)
  const offered = onQuote !== undefined || onAsk !== undefined
  // Where the sheet stands over them: nowhere while they are out of sight, or the selection went; there already, it isn't drawn again.
  const place = useEffectEvent(() => {
    const root = within.current
    const selection = document.getSelection()
    if (selection === null || selection.rangeCount === 0 || selection.isCollapsed) picked.current = null
    if (picked.current === null || root === null || selection === null) return setAt(null)
    const range = selection.getRangeAt(0)
    const rect = range.getBoundingClientRect()
    const sight = sightOf(root, range.startContainer)
    if (rect.bottom < sight.top || rect.top > sight.bottom) return setAt(null)
    const x = rect.left + rect.width / 2
    const y = Math.max(rect.top, sight.top + ROOM)
    setAt((now) => (now?.x === x && now.y === y ? now : { x, y }))
  })
  // What is selected now, read once it settles.
  const look = useEffectEvent(() => {
    picked.current = offered ? wordsSelected(document.getSelection(), within.current) : null
    place()
  })
  const done = (act: (words: string) => void, said: string) => {
    act(said)
    document.getSelection()?.removeAllRanges()
    picked.current = null
    setAt(null)
  }
  // Q, with words selected here and nothing being typed: quoted, as the button does.
  const key = useEffectEvent((event: KeyboardEvent) => {
    if (onQuote === undefined || event.key.toLowerCase() !== QUOTE_KEY || event.repeat || event.defaultPrevented) return
    if (event.metaKey || event.ctrlKey || event.altKey || event.isComposing || typing(event.target)) return
    const said = wordsSelected(document.getSelection(), within.current)
    if (said === null) return
    event.preventDefault()
    done(onQuote, said)
  })
  useEffect(() => {
    let frame = 0
    // Once the selection settles, after the press or the key that made it.
    const later = () => setTimeout(look, 0)
    const follow = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(place)
    }
    const onKey = (event: KeyboardEvent) => key(event)
    document.addEventListener('mouseup', later)
    document.addEventListener('keyup', later)
    document.addEventListener('scroll', follow, true)
    window.addEventListener('keydown', onKey)
    return () => {
      cancelAnimationFrame(frame)
      document.removeEventListener('mouseup', later)
      document.removeEventListener('keyup', later)
      document.removeEventListener('scroll', follow, true)
      window.removeEventListener('keydown', onKey)
    }
  }, [])
  if (at === null || !offered) return null
  // Pressed, the selection stays until what it is pressed for takes the words.
  const keep = (event: { preventDefault: () => void }) => event.preventDefault()
  const press = (act: (words: string) => void) => () => {
    if (picked.current !== null) done(act, picked.current)
  }
  return createPortal(
    <div className={cx('ch-root', s.sheet)} style={{ left: at.x, top: at.y }}>
      {onQuote !== undefined && (
        <Button
          size="small"
          variant="quiet"
          icon="quote"
          kbd={QUOTE_KEY.toUpperCase()}
          aria-label={t.quote}
          aria-keyshortcuts={QUOTE_KEY.toUpperCase()}
          onMouseDown={keep}
          onClick={press(onQuote)}
        >
          {t.quote}
        </Button>
      )}
      {onAsk !== undefined && (
        <Button size="small" variant="quiet" icon="plus" onMouseDown={keep} onClick={press(onAsk)}>
          {t.ask}
        </Button>
      )}
    </div>,
    document.body,
  )
}
