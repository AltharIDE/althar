import { fireEvent, render, screen } from '@testing-library/react'
import { Activity, useInsertionEffect, useRef, useState } from 'react'
import { afterEach, beforeEach, describe, expect, it, type MockInstance, vi } from 'vitest'

import { ListMotion } from '../../../src/lib/motion/ListMotion'
import { MOTION } from '../../../src/lib/motion/motion'

/*
 * jsdom lays nothing out and animates nothing. Here each item stands where
 * its place in its list puts it (lists side by side, rows 50 px apart), and
 * `animate` records what it was asked, finishing or cancelling on demand.
 */

interface Played {
  readonly el: Element
  readonly keyframes: Keyframe[]
  readonly timing: KeyframeAnimationOptions
  readonly animation: Animation
  /** Called when the animation is cancelled. */
  readonly cancel: () => void
  finish(): void
}

let played: Played[] = []
const live = new Map<Element, Animation[]>()

function stubAnimations() {
  Element.prototype.animate = function animate(
    this: Element,
    keyframes: Keyframe[] | PropertyIndexedKeyframes | null,
    timing?: number | KeyframeAnimationOptions,
  ) {
    const listeners: Record<string, Array<() => void>> = {}
    const fire = (type: string) => {
      live.set(
        this,
        (live.get(this) ?? []).filter((one) => one !== animation),
      )
      for (const one of listeners[type] ?? []) one()
    }
    // As in a browser, the cancel event comes later.
    const cancel = vi.fn(() => queueMicrotask(() => fire('cancel')))
    const animation = {
      id: '',
      cancel,
      addEventListener: (type: string, listener: () => void) => {
        ;(listeners[type] ??= []).push(listener)
      },
    } as unknown as Animation
    live.set(this, [...(live.get(this) ?? []), animation])
    played.push({
      el: this,
      keyframes: keyframes as Keyframe[],
      timing: timing as KeyframeAnimationOptions,
      animation,
      cancel,
      finish: () => fire('finish'),
    })
    return animation
  }
  Element.prototype.getAnimations = function getAnimations(this: Element) {
    return live.get(this) ?? []
  }
}

/**
 * Where layout puts an item: its list across, its place down (the first narrower, where `narrowFirst`), from where the
 * lists' room stands where it is in one (`data-room`), from the page's start elsewhere; the room itself where `room` has
 * it; a copy where it is laid; anything else, nowhere.
 */
const placed = (el: Element) => {
  if (el.hasAttribute('data-room')) return new DOMRect(room.left, 0, room.width, room.height)
  if (el.parentElement !== null && el.parentElement === layer()) {
    const { left, top, width, height, scale } = (el as HTMLElement).style
    // Scaled about its middle, as a browser shows it.
    const [kx = 1, ky = kx] = scale === undefined || scale === '' ? [] : scale.split(' ').map(Number)
    const w = Number.parseFloat(width)
    const h = Number.parseFloat(height)
    return new DOMRect(Number.parseFloat(left) + (w - w * kx) / 2, Number.parseFloat(top) + (h - h * ky) / 2, w * kx, h * ky)
  }
  const list = el.closest('ol')
  if (list === null || !el.hasAttribute('data-move')) return new DOMRect(0, 0, 0, 0)
  const lists = [...(list.parentElement?.querySelectorAll('ol') ?? [])]
  const place = [...list.querySelectorAll('[data-move]')].indexOf(el)
  const left = list.closest('[data-room]') === null ? 0 : room.left
  return new DOMRect(left + lists.indexOf(list) * 300, place * 50, narrowFirst && place === 0 ? 200 : 280, 40)
}

/** Where the lists' room stands across the page, and how wide and high it is. */
let room = { left: 0, width: 900, height: 600 }
let narrowFirst = false
let reduced = false
let visible = true
/** Where each element stands: jsdom lays nothing out, so each is placed by its list (`placed`). */
let rects: MockInstance<() => DOMRect>

beforeEach(() => {
  played = []
  live.clear()
  room = { left: 0, width: 900, height: 600 }
  narrowFirst = false
  reduced = false
  visible = true
  stubAnimations()
  rects = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function rect(this: Element) {
    return placed(this)
  })
  Object.defineProperty(Element.prototype, 'checkVisibility', { value: () => visible, configurable: true })
  vi.spyOn(window, 'matchMedia').mockImplementation((query: string) => ({ matches: reduced && query.includes('reduce') }) as MediaQueryList)
})

afterEach(() => {
  vi.restoreAllMocks()
  delete (Element.prototype as Partial<Element>).animate
  delete (Element.prototype as Partial<Element>).getAnimations
  delete (Element.prototype as Partial<Element>).checkVisibility
  document.body.querySelectorAll('[aria-hidden="true"]').forEach((one) => one.remove())
})

/** Lists of keys, each a list side by side. */
function Lists({
  lists,
  enter,
  still = false,
  steady = false,
  at,
  seen = [],
  version,
}: {
  lists: ReadonlyArray<ReadonlyArray<string>>
  enter?: 'rise' | 'grow'
  still?: boolean
  steady?: boolean
  /** Where the lists' room stands once this is drawn: it moves in the same commit, as a divider dragged beside them has it. */
  at?: typeof room
  /** Keys marked as having come to where they are drawn before. */
  seen?: ReadonlyArray<string>
  version?: unknown
}) {
  const ref = useRef<HTMLDivElement>(null)
  // As the document changes, after the lists' places were taken.
  useInsertionEffect(() => {
    if (at !== undefined) room = at
  })
  return (
    <div ref={ref} data-room>
      <ListMotion
        within={ref}
        still={still}
        steady={steady}
        {...(enter === undefined ? {} : { enter })}
        {...(version === undefined ? {} : { version })}
      >
        {lists.map((keys, i) => (
          <ol key={i}>
            {keys.map((key) => (
              <li key={key} data-move={key} {...(seen.includes(key) ? { 'data-move-seen': '' } : {})}>
                {key}
              </li>
            ))}
          </ol>
        ))}
      </ListMotion>
    </div>
  )
}

/** Steady lists within a window's own ListMotion, beside a list of the window's: a board beside the conversation. */
function Window({ lists, outside, at }: { lists: ReadonlyArray<ReadonlyArray<string>>; outside: ReadonlyArray<string>; at?: typeof room }) {
  const ref = useRef<HTMLDivElement>(null)
  return (
    <div ref={ref}>
      <ListMotion within={ref}>
        <ol>
          {outside.map((key) => (
            <li key={key} data-move={key}>
              {key}
            </li>
          ))}
        </ol>
        <Lists lists={lists} steady {...(at === undefined ? {} : { at })} />
      </ListMotion>
    </div>
  )
}

/* A line with an order of its own, as up next has, the first of the lists, beside one of the board's; where `versioned`, its order is its version. */
function Line({ keys, still, versioned }: { keys: ReadonlyArray<string>; still: boolean; versioned: boolean }) {
  const ref = useRef<HTMLOListElement>(null)
  const [order, setOrder] = useState<ReadonlyArray<string> | null>(null)
  const shown = order ?? keys
  return (
    <ListMotion within={ref} still={still} {...(versioned ? { version: shown.join(' ') } : {})}>
      <ol ref={ref}>
        {shown.map((key) => (
          <li key={key} data-move={key}>
            <button type="button" onClick={() => setOrder([key, ...shown.filter((one) => one !== key)])}>
              {key}
            </button>
          </li>
        ))}
      </ol>
    </ListMotion>
  )
}

function Nested({
  line,
  rest,
  still = false,
  versioned = false,
}: {
  line: ReadonlyArray<string>
  rest: ReadonlyArray<string>
  still?: boolean
  /** Each list given its keys as its version. */
  versioned?: boolean
}) {
  const ref = useRef<HTMLDivElement>(null)
  return (
    <div ref={ref}>
      <ListMotion within={ref} {...(versioned ? { version: rest } : {})}>
        <Line keys={line} still={still} versioned={versioned} />
        <ol>
          {rest.map((key) => (
            <li key={key} data-move={key}>
              {key}
            </li>
          ))}
        </ol>
      </ListMotion>
    </div>
  )
}

const item = (key: string) => document.querySelector<HTMLElement>(`[data-move="${key}"]`)!
const layer = () => document.querySelector<HTMLElement>('body > [aria-hidden="true"]')
const of = (el: Element) => played.filter((one) => one.el === el)

describe('ListMotion', () => {
  it('moves nothing the first time a list is drawn', () => {
    render(<Lists lists={[['a', 'b', 'c']]} />)
    expect(played).toEqual([])
  })

  it('slides an item that changed places from where it stood, on the move spring', () => {
    const { rerender } = render(<Lists lists={[['a', 'b', 'c']]} />)
    rerender(<Lists lists={[['c', 'a', 'b']]} />)
    const c = of(item('c'))[0]!
    expect(c.keyframes).toEqual([{ translate: '0px 100px' }, { translate: '0px 0px' }])
    expect(c.timing).toEqual(MOTION.move)
    expect(of(item('a'))[0]!.keyframes[0]).toEqual({ translate: '0px -50px' })
    // The one that went furthest rides above the others while they pass.
    expect(item('c').style.zIndex).toBe('2')
    expect(item('a').style.zIndex).toBe('1')
    c.finish()
    expect(item('c').style.zIndex).toBe('')
    expect(item('c').style.position).toBe('')
  })

  it('where its room is the page’s, moves nothing in an update that moved the list itself or changed its size', () => {
    // A divider dragged beside a board, drawn in the same commit as the board: every card stands elsewhere on the page.
    const { rerender } = render(<Lists lists={[['a', 'b'], ['c']]} steady />)
    rerender(<Lists lists={[['a', 'b'], ['c']]} steady at={{ left: 120, width: 780, height: 600 }} />)
    expect(played).toEqual([])
    // Nor where the board changed only its width, nor where its items changed places in that same commit.
    rerender(<Lists lists={[['b', 'a'], ['c']]} steady at={{ left: 120, width: 700, height: 600 }} />)
    expect(played).toEqual([])
    // Nor where only its height changed, nor where an item came in that same commit: it shows at once.
    rerender(<Lists lists={[['b', 'a', 'd'], ['c']]} steady at={{ left: 120, width: 700, height: 520 }} />)
    expect(played).toEqual([])
    // Its room as it was, its items' own moves move them.
    rerender(<Lists lists={[['a', 'b', 'd'], ['c']]} steady />)
    expect(of(item('a'))[0]!.keyframes[0]).toEqual({ translate: '0px 50px' })
  })

  it('where its room is the page’s, stops what moves its items once the list itself moves, a copy on its way included', () => {
    const { rerender } = render(<Lists lists={[['a', 'b'], ['c']]} steady />)
    // b changes lists: a copy of it travels above the page, to where b is laid out now.
    rerender(<Lists lists={[['a'], ['b', 'c']]} steady />)
    const trip = of(layer()!.firstElementChild!)[0]!
    expect(item('b').style.visibility).toBe('hidden')
    // The board moves on the way, and b with it: the copy would land where b no longer is. It goes, and b shows in its place.
    rerender(<Lists lists={[['a'], ['b', 'c']]} steady at={{ left: 120, width: 780, height: 600 }} />)
    expect(trip.cancel).toHaveBeenCalled()
    expect(item('b').style.visibility).toBe('')
    expect(layer()!.childElementCount).toBe(0)
  })

  it('keeps a room of its own within a list that moves the whole window', () => {
    // As the board is within the project's window, whose ListMotion lets a message travel to the composer (DEV-222).
    const { rerender } = render(<Window lists={[['a', 'b'], ['c']]} outside={['m', 'n']} />)
    // The board moves, and in that same commit the window's own list changes order.
    rerender(<Window lists={[['a', 'b'], ['c']]} outside={['n', 'm']} at={{ left: 120, width: 780, height: 600 }} />)
    // None of the board's cards moves: they went with it. The window's own items move as ever.
    for (const key of ['a', 'b', 'c']) expect(of(item(key))).toEqual([])
    expect(of(item('m'))[0]!.keyframes[0]).toEqual({ translate: '0px -50px' })
    // The board where it was, its cards' own moves move them.
    rerender(<Window lists={[['b', 'a'], ['c']]} outside={['n', 'm']} at={{ left: 120, width: 780, height: 600 }} />)
    expect(of(item('a'))[0]!.keyframes[0]).toEqual({ translate: '0px -50px' })
  })

  it('where its room is its items’, slides them by as far as it moved', () => {
    // As a row of tabs that grows and shrinks with them: what moves it is theirs. The board's cards slid off their lanes so.
    const { rerender } = render(<Lists lists={[['a', 'b']]} />)
    rerender(<Lists lists={[['a', 'b']]} at={{ left: 120, width: 780, height: 600 }} />)
    expect(of(item('a'))[0]!.keyframes[0]).toEqual({ translate: '-120px 0px' })
  })

  it('lets a move on its way to the same place carry on, and turns one sent elsewhere from where it is', () => {
    const { rerender } = render(<Lists lists={[['a', 'b', 'c']]} />)
    rerender(<Lists lists={[['c', 'a', 'b']]} />)
    const first = of(item('c'))[0]!
    // Drawn again, nothing changed: what moves goes on.
    rerender(<Lists lists={[['c', 'a', 'b']]} />)
    expect(first.cancel).not.toHaveBeenCalled()
    expect(of(item('c'))).toHaveLength(1)
    // Sent elsewhere mid-way: it stops, puts back what it changed, and goes on from there.
    rerender(<Lists lists={[['a', 'b', 'c']]} />)
    expect(first.cancel).toHaveBeenCalled()
    expect(of(item('c'))).toHaveLength(2)
    expect(of(item('c'))[1]!.keyframes[0]).toEqual({ translate: '0px -100px' })
  })

  it('carries an item that changed lists above the page, while it waits unseen in its new place', () => {
    const { rerender } = render(<Lists lists={[['a', 'b'], ['c']]} />)
    rerender(<Lists lists={[['a'], ['b', 'c']]} />)
    const b = item('b')
    expect(b.style.visibility).toBe('hidden')
    const twin = layer()!.firstElementChild as HTMLElement
    expect(twin.textContent).toBe('b')
    expect(twin.hasAttribute('data-move')).toBe(false)
    expect(twin.style.left).toBe('300px')
    const trip = of(twin)[0]!
    expect(trip.keyframes).toEqual([{ translate: '-300px 50px' }, { translate: '0px 0px' }])
    // Where it showed when the page changed again mid-way is the copy's place, not its own.
    trip.finish()
    expect(b.style.visibility).toBe('')
    expect(twin.isConnected).toBe(false)
  })

  it('lands a copy where its item shows, though its place moves as it travels', async () => {
    const { rerender } = render(<Lists lists={[['a', 'b'], ['c']]} />)
    rerender(<Lists lists={[['a'], ['b', 'c']]} />)
    const twin = layer()!.firstElementChild as HTMLElement
    expect(twin.style.top).toBe('0px')
    // Its lane lays it a row further down, and narrower, by itself: no update of the list's.
    narrowFirst = true
    await vi.waitFor(() => expect(twin.style.width).toBe('200px'))
    const row = document.createElement('li')
    row.dataset.move = 'x'
    item('b').before(row)
    await vi.waitFor(() => expect(twin.style.top).toBe('50px'))
    expect(of(twin)).toHaveLength(1)
    of(twin)[0]!.finish()
    row.remove()
    expect(twin.isConnected).toBe(false)
  })

  it('carries nothing to where an item has come before: it is drawn there, once the lists change again', () => {
    const { rerender } = render(<Lists lists={[['a', 'b'], ['c']]} />)
    // b changes lists: it travels there, the first time.
    rerender(<Lists lists={[['a'], ['b', 'c']]} />)
    expect(layer()!.children).toHaveLength(1)
    of(item('b')).forEach((one) => one.finish())
    for (const one of [...layer()!.children]) of(one).forEach((trip) => trip.finish())
    played = []
    // It leaves and comes back, now seen there: no copy travels, and it doesn't come in.
    rerender(<Lists lists={[['a', 'b'], ['c']]} />)
    played = []
    rerender(<Lists lists={[['a'], ['b', 'c']]} seen={['b']} />)
    expect(layer()?.children.length ?? 0).toBe(0)
    expect(item('b').style.visibility).toBe('')
    expect(of(item('b'))).toEqual([])
  })

  it('brings no item in again that has come before, and still slides it where its place changes', () => {
    const { rerender } = render(<Lists lists={[['a', 'b']]} seen={['c']} />)
    rerender(<Lists lists={[['a', 'b', 'c']]} seen={['c']} />)
    expect(of(item('c'))).toEqual([])
    rerender(<Lists lists={[['c', 'a', 'b']]} seen={['c']} />)
    expect(of(item('c'))[0]!.keyframes).toEqual([{ translate: '0px 100px' }, { translate: '0px 0px' }])
  })

  it('brings a new item in, rising, or growing where the list says', () => {
    const { rerender, unmount } = render(<Lists lists={[['a']]} />)
    rerender(<Lists lists={[['a', 'b']]} />)
    expect(of(item('b'))[0]!.keyframes).toEqual([
      { opacity: 0, translate: '0px 6px', scale: '0.96' },
      { opacity: 1, translate: '0px 0px', scale: '1' },
    ])
    expect(of(item('b'))[0]!.timing).toEqual(MOTION.enter)
    unmount()
    const grown = render(<Lists lists={[['a']]} enter="grow" />)
    grown.rerender(<Lists lists={[['a', 'b']]} enter="grow" />)
    expect(of(item('b'))[0]!.keyframes[0]).toEqual({ opacity: 0, scale: '0.9' })
  })

  it('fades a gone item where it stood, as its own copy, quicker than it came', () => {
    const { rerender } = render(<Lists lists={[['a', 'b']]} />)
    const b = item('b')
    rerender(<Lists lists={[['a']]} />)
    expect(b.parentElement).toBe(layer())
    expect(b.style.top).toBe('50px')
    const fade = of(b)[0]!
    expect(fade.keyframes.at(-1)).toEqual({ opacity: 0, scale: '0.96' })
    expect(fade.timing).toEqual(MOTION.exit)
    fade.finish()
    expect(b.isConnected).toBe(false)
  })

  it('lays its copies out as the items are, drawn smaller on a page that shows the app smaller: no wrapping, no cut parts', () => {
    // A picture of the app at half its size, as the site shows the board: each item 560 × 80 laid out, 280 × 40 on the page.
    vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockReturnValue(560)
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(80)
    const { rerender } = render(<Lists lists={[['a', 'b'], ['c']]} />)
    // b changes lists: its copy is laid out at b's own size, scaled about its middle onto where b shows, and travels there.
    rerender(<Lists lists={[['a'], ['b', 'c']]} />)
    const twin = layer()!.firstElementChild as HTMLElement
    expect([twin.style.width, twin.style.height, twin.style.scale]).toEqual(['560px', '80px', '0.5 0.5'])
    expect(twin.getBoundingClientRect()).toEqual(new DOMRect(300, 0, 280, 40))
    expect(of(twin)[0]!.keyframes[0]).toEqual({ translate: '-300px 50px' })
    // a goes: it fades where it showed, laid out the same, shrinking a little from the scale it's drawn at.
    const a = item('a')
    rerender(<Lists lists={[[], ['b', 'c']]} />)
    expect(a.parentElement).toBe(layer())
    expect(a.getBoundingClientRect()).toEqual(new DOMRect(0, 0, 280, 40))
    expect(of(a).at(-1)!.keyframes.at(-1)).toEqual({ opacity: 0, scale: '0.48 0.48' })
  })

  it('slides an item still growing in from where it stood, and no further: its own scale is no part of the page’s', () => {
    // Laid out 280 × 40, and shown at nine tenths of it as it grows in.
    vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockReturnValue(280)
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(40)
    rects.mockImplementation(function rect(this: Element) {
      const { left, top, width, height } = placed(this)
      return new DOMRect(left + width * 0.05, top + height * 0.05, width * 0.9, height * 0.9)
    })
    const { rerender } = render(<Lists lists={[['a', 'b']]} />)
    for (const key of ['a', 'b']) item(key).style.scale = '0.9'
    rerender(<Lists lists={[['b', 'a']]} />)
    expect(of(item('b')).at(-1)!.keyframes[0]).toEqual({ translate: '0px 50px' })
  })

  it('fades an item gone mid-slide where it showed, its slide put away first', async () => {
    const { rerender } = render(<Lists lists={[['a', 'b', 'c']]} />)
    rerender(<Lists lists={[['c', 'a', 'b']]} />)
    const c = item('c')
    rerender(<Lists lists={[['a', 'b']]} />)
    await Promise.resolve()
    expect(c.parentElement).toBe(layer())
    // The slide's own cancel, coming after, changes nothing of the copy.
    expect(c.style.position).toBe('absolute')
    expect(c.style.zIndex).toBe('')
    expect(of(c).at(-1)!.keyframes.at(-1)).toEqual({ opacity: 0, scale: '0.96' })
  })

  it('ends a journey under way where its item is drawn again elsewhere: one copy travels on, from where the first showed', () => {
    const { rerender } = render(<Lists lists={[['a', 'b'], [], []]} />)
    rerender(<Lists lists={[['a'], ['b'], []]} />)
    const first = played.at(-1)!
    rerender(<Lists lists={[['a'], [], ['b']]} />)
    expect(first.cancel).toHaveBeenCalled()
    expect(first.el.isConnected).toBe(false)
    expect(layer()!.childElementCount).toBe(1)
    expect(of(layer()!.firstElementChild!)[0]!.keyframes[0]).toEqual({ translate: '-300px 0px' })
    expect(item('b').style.visibility).toBe('hidden')
  })

  it('puts away what it set moving when its list goes: nothing of one screen travels over the next', () => {
    const { rerender, unmount } = render(
      <Lists
        lists={[
          ['a', 'b'],
          ['c', 'd'],
        ]}
      />,
    )
    rerender(<Lists lists={[['a'], ['b', 'c']]} />)
    // b travels, d fades where it stood.
    expect(layer()!.childElementCount).toBe(2)
    unmount()
    expect(layer()!.childElementCount).toBe(0)
  })

  it('puts away what it set moving when its screen hides, and shows the item it travelled for', () => {
    const { rerender } = render(
      <Activity mode="visible">
        <Lists lists={[['a', 'b'], ['c']]} />
      </Activity>,
    )
    rerender(
      <Activity mode="visible">
        <Lists lists={[['a'], ['b', 'c']]} />
      </Activity>,
    )
    const b = item('b')
    expect(b.style.visibility).toBe('hidden')
    rerender(
      <Activity mode="hidden">
        <Lists lists={[['a'], ['b', 'c']]} />
      </Activity>,
    )
    expect(layer()!.childElementCount).toBe(0)
    expect(b.style.visibility).toBe('')
  })

  it('leaves a list to a drag while it is still: what moved stops, and nothing moves until the drag lets go', () => {
    const { rerender } = render(<Lists lists={[['a', 'b', 'c']]} />)
    rerender(<Lists lists={[['c', 'a', 'b']]} />)
    const slide = of(item('c'))[0]!
    rerender(<Lists lists={[['c', 'a', 'b']]} still />)
    expect(slide.cancel).toHaveBeenCalled()
    played = []
    rerender(<Lists lists={[['a', 'c', 'b']]} still />)
    // Let go: the order it lands in is the drag's.
    rerender(<Lists lists={[['a', 'b', 'c']]} />)
    expect(played).toEqual([])
    rerender(<Lists lists={[['c', 'a', 'b']]} />)
    expect(of(item('c'))).toHaveLength(1)
  })

  it('moves a list within another, changed by its own state, once, from the outer one', () => {
    render(<Nested line={['a', 'b', 'c']} rest={['x']} />)
    fireEvent.click(screen.getByRole('button', { name: 'c' }))
    expect(of(item('c'))).toHaveLength(1)
    expect(of(item('c'))[0]!.keyframes[0]).toEqual({ translate: '0px 100px' })
    expect(of(item('a'))[0]!.keyframes[0]).toEqual({ translate: '0px -50px' })
  })

  it('carries an item from a list within to the outer one once: no arrival, and no fading where it stood', () => {
    const { rerender } = render(<Nested line={['a', 'b', 'c']} rest={['x']} />)
    rerender(<Nested line={['a', 'b']} rest={['c', 'x']} />)
    expect(layer()!.childElementCount).toBe(1)
    expect(of(layer()!.firstElementChild!)[0]!.keyframes[0]).toEqual({ translate: '-300px 100px' })
    expect(of(item('c'))).toEqual([])
  })

  it('leaves a still list within to its drag, though the outer one moves', () => {
    const { rerender } = render(<Nested line={['a', 'b']} rest={['x']} />)
    rerender(<Nested line={['b', 'a']} rest={['y', 'x']} still />)
    expect(of(item('a'))).toEqual([])
    expect(of(item('b'))).toEqual([])
    expect(of(item('x'))[0]!.keyframes[0]).toEqual({ translate: '0px -50px' })
    expect(of(item('y'))).toHaveLength(1)
  })

  it('lets a whole list go at once: its items leave with it', () => {
    const { rerender } = render(<Lists lists={[['a'], ['b']]} />)
    const b = item('b')
    rerender(<Lists lists={[['a']]} />)
    expect(of(b)).toEqual([])
  })

  it('draws a list changed all at once afresh: more than six coming, or going, show or go at once', () => {
    const many = ['1', '2', '3', '4', '5', '6', '7']
    const { rerender } = render(<Lists lists={[['a']]} />)
    rerender(<Lists lists={[['a', ...many]]} />)
    expect(played).toEqual([])
    rerender(<Lists lists={[['a']]} />)
    expect(played).toEqual([])
  })

  it('leaves an item still where its width changed: the window or a lane did, not the order', () => {
    narrowFirst = true
    const { rerender } = render(<Lists lists={[['a', 'b', 'c']]} />)
    rerender(<Lists lists={[['c', 'b', 'a']]} />)
    expect(played).toEqual([])
  })

  it('with reduced motion, moves nothing: what comes and goes only fades', () => {
    reduced = true
    const { rerender } = render(<Lists lists={[['a', 'b', 'c'], []]} />)
    const c = item('c')
    rerender(<Lists lists={[['d', 'b', 'a'], ['x']]} />)
    expect(of(item('a'))).toEqual([])
    expect(of(item('d'))[0]!.keyframes).toEqual([{ opacity: 0 }, { opacity: 1 }])
    expect(of(c)[0]!.keyframes).toEqual([{ opacity: 1 }, { opacity: 0 }])
  })

  it('reads nothing of the page where its version stays: drawn again for a word typed or a second ticking, nothing can move', () => {
    const { rerender } = render(<Lists lists={[['a', 'b', 'c']]} version="a b c" />)
    const found = vi.spyOn(Element.prototype, 'querySelectorAll')
    rects.mockClear()
    rerender(<Lists lists={[['a', 'b', 'c']]} version="a b c" />)
    expect(rects).not.toHaveBeenCalled()
    expect(found).not.toHaveBeenCalled()
    // Its version moves with its order: what changed places slides.
    rerender(<Lists lists={[['c', 'a', 'b']]} version="c a b" />)
    expect(rects).toHaveBeenCalled()
    expect(of(item('c'))[0]!.keyframes).toEqual([{ translate: '0px 100px' }, { translate: '0px 0px' }])
  })

  it('compares a version made of entries one at a time: a new array of the same keys is the same version', () => {
    const { rerender } = render(<Lists lists={[['a'], ['b']]} version={['a', 'b']} />)
    rects.mockClear()
    rerender(<Lists lists={[['a'], ['b']]} version={['a', 'b']} />)
    expect(rects).not.toHaveBeenCalled()
    rerender(<Lists lists={[['a', 'b'], []]} version={['a b', '']} />)
    expect(layer()!.childElementCount).toBe(1)
  })

  it('hands the list around it an update only where its own version changed, and moves what is in both then', () => {
    const { rerender } = render(<Nested line={['a', 'b', 'c']} rest={['x']} versioned />)
    rects.mockClear()
    // Both drawn again, neither's keys changed: nothing reads the page.
    rerender(<Nested line={['a', 'b', 'c']} rest={['x']} versioned />)
    expect(rects).not.toHaveBeenCalled()
    // The line's own order changes, the outer one's doesn't: the outer one moves what is in the line, once.
    fireEvent.click(screen.getByRole('button', { name: 'c' }))
    expect(of(item('c'))).toHaveLength(1)
    expect(of(item('c'))[0]!.keyframes[0]).toEqual({ translate: '0px 100px' })
    expect(of(item('x'))).toEqual([])
  })

  it('moves nothing while the list does not show, nor where the browser does not animate', () => {
    visible = false
    const { rerender } = render(<Lists lists={[['a', 'b']]} />)
    rerender(<Lists lists={[['b', 'a', 'c']]} />)
    expect(played).toEqual([])
    visible = true
    delete (Element.prototype as Partial<Element>).animate
    rerender(<Lists lists={[['a', 'b']]} />)
    expect(played).toEqual([])
  })
})
