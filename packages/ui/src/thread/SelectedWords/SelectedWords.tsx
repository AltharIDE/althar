import { type RefObject, useEffect, useEffectEvent, useState } from 'react'
import { createPortal } from 'react-dom'

import { cx } from '../../lib/dom/cx'
import { Button } from '../../primitives/Button/Button'
import { wordsSelected } from './selected'
import s from './SelectedWords.module.css'

export interface SelectedWordsText {
  quote: string
  ask: string
}

export const selectedWordsText: SelectedWordsText = { quote: 'Quote', ask: 'Ask in an aside' }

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

/** How far under the conversation's top the buttons stay, where the words selected start above it. */
const ROOM = 40

/** Whether a key is the person typing: in a field, or anything written in. */
const typing = (target: EventTarget | null) =>
  target instanceof Element && target.closest('input, textarea, select, [contenteditable="true"], [role="textbox"]') !== null

/**
 * Words an agent said, selected in a conversation (`wordsSelected`): what
 * can be done with them, in a small sheet over them that grows from them.
 * Quote, where the conversation has a composer to put them in, and Ask in
 * an aside, in the coordinator's. Pressed, the selection goes, and what was
 * done with them shows where it was done. Q quotes them from the keyboard.
 * The sheet follows them as the conversation scrolls, and stays under its
 * top while they start above it; it goes once they are out of its sight.
 */
export function SelectedWords({ within, onQuote, onAsk, text }: SelectedWordsProps) {
  const t = { ...selectedWordsText, ...text }
  const [at, setAt] = useState<{ readonly x: number; readonly y: number; readonly words: string } | null>(null)
  const offered = onQuote !== undefined || onAsk !== undefined
  // What is selected now, and where: nothing where it holds none of an agent's words here, or they are out of sight.
  const look = useEffectEvent(() => {
    const root = within.current
    const selection = document.getSelection()
    const words = offered ? wordsSelected(selection, root) : null
    if (words === null || root === null || selection === null) return setAt(null)
    const rect = selection.getRangeAt(0).getBoundingClientRect()
    const box = root.getBoundingClientRect()
    if (box.height > 0 && (rect.bottom < box.top || rect.top > box.bottom)) return setAt(null)
    setAt({ x: rect.left + rect.width / 2, y: Math.max(rect.top, box.top + ROOM), words })
  })
  const done = (act: (words: string) => void, words: string) => {
    act(words)
    document.getSelection()?.removeAllRanges()
    setAt(null)
  }
  // Q, with words selected here and nothing being typed: quoted, as the button does.
  const key = useEffectEvent((event: KeyboardEvent) => {
    if (onQuote === undefined || event.key.toLowerCase() !== QUOTE_KEY || event.repeat || event.defaultPrevented) return
    if (event.metaKey || event.ctrlKey || event.altKey || typing(event.target)) return
    const words = wordsSelected(document.getSelection(), within.current)
    if (words === null) return
    event.preventDefault()
    done(onQuote, words)
  })
  useEffect(() => {
    let frame = 0
    // Once the selection settles, after the press or the key that made it.
    const later = () => setTimeout(look, 0)
    const follow = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(look)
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
          onClick={() => done(onQuote, at.words)}
        >
          {t.quote}
        </Button>
      )}
      {onAsk !== undefined && (
        <Button size="small" variant="quiet" icon="plus" onMouseDown={keep} onClick={() => done(onAsk, at.words)}>
          {t.ask}
        </Button>
      )}
    </div>,
    document.body,
  )
}
