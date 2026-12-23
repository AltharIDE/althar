import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { IDEAS_EVERY, Ideas } from '../../../src/home/Ideas/Ideas'

/*
 * The ideas over the home's composer: which is shown, when the next comes in,
 * and the morph between them, on the test's timers and an animate that keeps
 * what it is asked.
 */

const POOL = ['free up space on this Mac', 'find what’s holding port 6196', 'work out why this Mac is slow', 'tidy my desktop']

/** The idea the line says now: its words, without the sentence's start or those still dissolving. */
const shown = () => [...document.querySelectorAll('[data-word]:not([data-lead])')].map((word) => word.textContent).join(' ')

beforeEach(() => void vi.useFakeTimers())
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('the ideas over the composer', () => {
  it('starts at the idea it is told, and hands it over when pressed', () => {
    const onTake = vi.fn()
    render(<Ideas ideas={POOL} resting start={2} onTake={onTake} />)
    fireEvent.click(screen.getByRole('button', { name: 'Ask Althar to work out why this Mac is slow' }))
    expect(onTake).toHaveBeenCalledWith('work out why this Mac is slow')
  })

  it('is only read with nothing to take it', () => {
    const { container } = render(<Ideas ideas={POOL} resting start={0} />)
    expect(screen.queryByRole('button')).toBeNull()
    expect(container.querySelector('p')).toHaveTextContent('Ask Althar to free up space on this Mac')
  })

  it('starts its sentence in the window’s words', () => {
    render(<Ideas ideas={POOL} resting start={0} onTake={vi.fn()} text={{ lead: 'Try asking to' }} />)
    expect(screen.getByRole('button', { name: 'Try asking to free up space on this Mac' })).toBeInTheDocument()
  })

  it('picks one at random without a start', () => {
    vi.spyOn(Math, 'random').mockReturnValue(0.99)
    render(<Ideas ideas={POOL} resting />)
    expect(shown()).toBe('tidy my desktop')
  })

  it('swaps only while nothing is written', () => {
    const { rerender } = render(<Ideas ideas={POOL} resting={false} start={0} every={1000} />)
    act(() => void vi.advanceTimersByTime(5000))
    expect(shown()).toBe('free up space on this Mac')
    rerender(<Ideas ideas={POOL} resting start={0} every={1000} />)
    act(() => void vi.advanceTimersByTime(1000))
    expect(shown()).not.toBe('free up space on this Mac')
  })

  it('stands for its own time by default', () => {
    render(<Ideas ideas={POOL} resting start={0} />)
    act(() => void vi.advanceTimersByTime(IDEAS_EVERY - 1))
    expect(shown()).toBe('free up space on this Mac')
    act(() => void vi.advanceTimersByTime(1))
    expect(shown()).not.toBe('free up space on this Mac')
  })

  it('never shows the same idea twice in a row, whatever the draw', () => {
    const draws = [0, 0, 0.99, 0.99, 0.5, 0.5, 0.26, 0.74, 0, 0.99]
    let at = 0
    vi.spyOn(Math, 'random').mockImplementation(() => draws[at++ % draws.length] ?? 0)
    render(<Ideas ideas={POOL} resting start={0} every={1000} />)
    const seen = [shown()]
    for (let turn = 0; turn < 20; turn++) {
      act(() => void vi.advanceTimersByTime(1000))
      seen.push(shown())
    }
    for (let i = 1; i < seen.length; i++) expect(seen[i]).not.toBe(seen[i - 1])
    expect(new Set(seen).size).toBeGreaterThan(2)
  })

  it('waits while the window is behind others or a field is in use', () => {
    render(
      <>
        <Ideas ideas={POOL} resting start={0} every={1000} />
        <textarea aria-label="Ask anything" />
      </>,
    )
    Object.defineProperty(document, 'hidden', { value: true, configurable: true })
    act(() => void vi.advanceTimersByTime(3000))
    expect(shown()).toBe('free up space on this Mac')
    delete (document as unknown as Record<string, unknown>).hidden
    screen.getByRole('textbox', { name: 'Ask anything' }).focus()
    act(() => void vi.advanceTimersByTime(3000))
    expect(shown()).toBe('free up space on this Mac')
    screen.getByRole('textbox', { name: 'Ask anything' }).blur()
    act(() => void vi.advanceTimersByTime(1000))
    expect(shown()).not.toBe('free up space on this Mac')
  })

  it('picks again from the same draw when the pool changes', () => {
    const PROJECT = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h']
    const { rerender } = render(<Ideas ideas={POOL} resting start={1} />)
    expect(shown()).toBe('find what’s holding port 6196')
    // The second of four is three-eighths of the way along: the fourth of eight.
    rerender(<Ideas ideas={PROJECT} resting start={1} />)
    expect(shown()).toBe('d')
  })

  it('stays with a pool of one, and draws nothing with none', () => {
    const { rerender, container } = render(<Ideas ideas={['tidy my desktop']} resting every={1000} />)
    act(() => void vi.advanceTimersByTime(5000))
    expect(shown()).toBe('tidy my desktop')
    rerender(<Ideas ideas={[]} resting every={1000} />)
    expect(container).toBeEmptyDOMElement()
  })
})

describe('the morph', () => {
  /** What each element was asked to animate, and the animations, to finish. */
  const animations = () => {
    const asked: { element: HTMLElement; frames: Keyframe[] }[] = []
    const made: Animation[] = []
    Object.defineProperty(HTMLElement.prototype, 'animate', {
      configurable: true,
      writable: true,
      value(this: HTMLElement, frames: Keyframe[]) {
        asked.push({ element: this, frames })
        const animation = { onfinish: null, oncancel: null } as unknown as Animation
        made.push(animation)
        return animation
      },
    })
    return { asked, made }
  }
  afterEach(() => void delete (HTMLElement.prototype as unknown as Record<string, unknown>).animate)

  const swap = () => {
    render(<Ideas ideas={['free up space on this Mac', 'free up memory on this Mac']} resting start={0} every={1000} />)
    act(() => void vi.advanceTimersByTime(1000))
  }

  it('keeps the words both share, blurs in its own, and dissolves the rest where they stood, apart from what is read', () => {
    const { asked, made } = animations()
    swap()
    expect(shown()).toBe('free up memory on this Mac')
    // Only "memory" is new; jsdom lays nothing out, so nothing shared has anywhere to glide.
    const entering = asked.filter(({ element }) => element.dataset.word !== undefined)
    expect(entering.map(({ element }) => element.textContent)).toEqual(['memory'])
    expect(entering[0]?.frames[0]).toMatchObject({ opacity: 0, filter: 'blur(10px)' })
    // "space" goes, as a ghost in a layer the reader doesn't hear.
    const ghosts = document.querySelectorAll('[aria-hidden="true"] > span')
    expect([...ghosts].map((ghost) => ghost.textContent)).toEqual(['space'])
    for (const animation of made) (animation.onfinish as (() => void) | null)?.()
    expect(document.querySelectorAll('[aria-hidden="true"] > span')).toHaveLength(0)
  })

  it('only fades with motion reduced', () => {
    vi.spyOn(window, 'matchMedia').mockReturnValue({ matches: true } as unknown as MediaQueryList)
    const { asked } = animations()
    swap()
    expect(asked.map(({ frames }) => frames)).toEqual([
      [{ opacity: 0 }, { opacity: 1 }],
      [{ opacity: 1 }, { opacity: 0 }],
    ])
  })

  it('moves nothing where the page can’t animate', () => {
    swap()
    expect(shown()).toBe('free up memory on this Mac')
    expect(document.querySelectorAll('[aria-hidden="true"] > span')).toHaveLength(0)
  })
})
