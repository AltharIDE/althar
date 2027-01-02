import { Component, type ContextType, createContext, type ReactNode, type RefObject } from 'react'

import { MOTION, reducedMotion, SCALE } from './motion'

/*
 * Lists that move as a whole (DESIGN.md, Motion). Inside `within`, every
 * element with a `data-move` key is an item, keyed the same wherever it
 * shows: a task's id is its card's key in every lane of the board. Each time
 * the component that renders this updates, it takes where every item stands
 * just before the document changes, and once it has:
 *
 * - an item still there, somewhere else, slides from where it stood;
 * - an item drawn again somewhere else (a card that changed lanes) travels
 *   there as a copy drawn above the page, which no lane's edge cuts off,
 *   while the item waits unseen in its place;
 * - a new item comes in, and a gone one fades where it stood, where the
 *   list it was in still shows.
 *
 * Only `translate`, `scale` and `opacity` move, by the Web Animations API:
 * a move already on its way to the same place carries on, one sent
 * elsewhere turns from where it is, the item's own transform stays its own,
 * and nothing is laid out again. Nothing moves when the list is first drawn,
 * while it doesn't show, where an item changed width (the window or a lane
 * did, not the order), or where much of it changed at once: a screen drawn
 * afresh isn't an arrival. With reduced motion nothing travels; what comes
 * and goes only fades.
 *
 * Where the page sets the list's room (`steady`), as it does a board's beside
 * the conversation, an update in which the list itself moved or changed size
 * (a divider dragged beside it, the window resized, something drawn above it)
 * moves nothing either: its items went with it. What of ours was moving them
 * stops where they are laid out, as a copy on its way to where the item stood
 * on the page before would land off it, and what came or went in that update
 * shows, or goes, at once. A divider dragged beside the
 * board moves the board with each step, and React draws whatever else the
 * board had to draw (its clock, its tasks, a lane turned to a rail) in the
 * same commit as the divider's next width; taken for the items' own moves,
 * that would set every card sliding from where the board was, off its lane,
 * and each such commit would set it off again from where it showed.
 *
 * A list that changes by state of its own, such as the line up next, is
 * wrapped in a ListMotion of its own; within another, that one hands its
 * updates to the outer one, which takes and moves what is in both, once an
 * update. A list within another keeps its own room all the same: where the
 * board is in the window's (which lets a message travel from the
 * conversation to the composer), the board moving still moves none of its
 * cards, while what is elsewhere in the window moves as it would. While `still`, a list's items are someone else's to move (a drag):
 * nothing of ours does. When a list goes, or hides, what it set moving is
 * put away at once: nothing of one screen travels over the next.
 *
 * Taking where everything stands reads the whole of what it wraps, and lays
 * the page out again once the update is in, so a list given its `version`
 * does it only where that changed: a screen drawn again for each word typed
 * or streamed, or each second its clock ticks, reads nothing of the page
 * while what can move stays as it was. Within another, it hands that one
 * only the updates in which its own changed.
 */

/** More than this many items coming, or going, at once is a list drawn afresh: they show, or go, at once. */
const FRESH = 6

export type ListEnter = 'rise' | 'grow'

export interface ListMotionProps {
  /** The element its lists are in. */
  readonly within: RefObject<HTMLElement | null>
  /** How a new item comes in: rises a little into its place (a card, a row), or grows there (a chip, a tab). */
  readonly enter?: ListEnter
  /** While true, its items are a drag's to move, not ours: what moves them stops, and the update that ends it moves nothing. */
  readonly still?: boolean
  /**
   * Its room is the page's, not its items' (a board's lanes): an update in which `within` moved or changed size, as a
   * divider dragged beside it has it do, moves nothing, its items having gone with it, and stops what of ours moved them.
   */
  readonly steady?: boolean
  /**
   * What its items' places stand on: their keys, list by list, or what they are drawn from (the board's lanes). An update
   * that leaves it as it was moves nothing and reads nothing of the page; an array is compared entry by entry, anything
   * else as itself. Left out, any update may move something.
   */
  readonly version?: unknown
  readonly children?: ReactNode
}

/** Whether two versions are the same: arrays entry by entry, anything else as itself. */
const sameVersion = (one: unknown, other: unknown) =>
  Object.is(one, other) ||
  (Array.isArray(one) &&
    Array.isArray(other) &&
    one.length === other.length &&
    one.every((entry: unknown, index) => Object.is(entry, other[index])))

interface Stood {
  readonly el: HTMLElement
  /** Where it showed, a move of ours under way included. */
  readonly rect: DOMRect
  /** How big it is laid out, in its own px: what a copy of it is laid out at, once it's gone. */
  readonly size: Size
  /** The list it is in, past a list item wrapping it alone: a gone item fades only while this still shows. */
  readonly list: Element | null
  /** The rooms the page sets (`steady`) it was in. */
  readonly rooms: ReadonlyArray<HTMLElement>
}

/** Where a list whose room is the page's (`steady`) stood. */
interface Room {
  readonly root: HTMLElement
  readonly rect: DOMRect
}

interface Snapshot {
  readonly stood: ReadonlyMap<string, Stood>
  /** The lists within that were still: their items are left as they are. */
  readonly held: ReadonlyArray<HTMLElement>
  /** Where each list whose room is the page's (`steady`) stood, this one or one within. */
  readonly rooms: ReadonlyArray<Room>
}

/** The outermost ListMotion around, which moves what is in those within it. */
const Outer = createContext<ListMotion | null>(null)

export class ListMotion extends Component<ListMotionProps> {
  static override contextType = Outer
  declare context: ContextType<typeof Outer>

  /** Where each item stood before the update under way, taken once for it and those within. */
  private taken: Snapshot | null = null
  /** Those within, which hand their updates to this one. */
  private readonly inner = new Set<ListMotion>()
  /** Puts away what this one set moving. */
  private readonly own = new Set<() => void>()

  private get outer(): ListMotion {
    return this.context ?? this
  }

  override componentDidMount() {
    this.context?.inner.add(this)
  }

  override getSnapshotBeforeUpdate(was: ListMotionProps): true | null {
    if (was.still === true || this.props.still === true) return null
    // Nothing that can move changed: the page isn't read, and the list around it isn't told.
    if (this.props.version !== undefined && sameVersion(was.version, this.props.version)) return null
    return this.outer.take() ? true : null
  }

  override componentDidUpdate(was: ListMotionProps, _state: unknown, took: true | null) {
    if (took !== null) this.outer.play()
    // A drag took hold: what of ours moves its items stops where they are laid out.
    if (this.props.still === true && was.still !== true) {
      const root = this.props.within.current
      if (root !== null) for (const el of itemsIn(root)) running.get(el)?.stop()
    }
  }

  override componentWillUnmount() {
    // Gone, or hidden (React's Activity): nothing it set moving stays.
    this.context?.inner.delete(this)
    // Each, put away, leaves the set: one not yet reached is still there.
    for (const stop of this.own) stop()
    this.taken = null
  }

  /** Where each item stands, before the document changes: false where nothing can move. */
  private take() {
    if (this.taken !== null) return true
    const root = this.props.within.current
    if (root === null || !moves(root)) return false
    const held = [...this.inner].flatMap((one) =>
      one.props.still === true && one.props.within.current !== null ? [one.props.within.current] : [],
    )
    // This one's room, and those of the lists within: each keeps its own, whichever list moves what is in it.
    const rooms = [this, ...this.inner].flatMap((one): Room[] => {
      const room = one.props.within.current
      return one.props.steady === true && room !== null ? [{ root: room, rect: room.getBoundingClientRect() }] : []
    })
    const stood = new Map<string, Stood>()
    for (const el of itemsIn(root, held))
      stood.set(el.dataset.move!, {
        el,
        rect: running.get(el)?.shown() ?? el.getBoundingClientRect(),
        size: sizeOf(el),
        list: listOf(el),
        rooms: rooms.filter((one) => one.root.contains(el)).map((one) => one.root),
      })
    this.taken = { stood, held, rooms }
    return true
  }

  /** Moves each item from where it stood to where it is now, once an update. */
  private play() {
    const before = this.taken
    this.taken = null
    const root = this.props.within.current
    if (before === null || root === null || !moves(root)) return
    // A list whose room is the page's moved, or its room changed size: its items went with it, by none of their own, what
    // of ours moved them stops where they are laid out, and what came or went in it shows, or goes, at once.
    const shifted = before.rooms
      .filter((one) => one.root.isConnected && changed(one.rect, one.root.getBoundingClientRect()))
      .map((one) => one.root)
    const inShifted = (was: Stood) => was.rooms.some((one) => shifted.includes(one))
    if (shifted.length > 0) {
      // Those taken before as well as those there now: one drawn again elsewhere is another element, its copy the old one's.
      const stop = [...[...before.stood.values()].filter(inShifted).map((was) => was.el), ...shifted.flatMap((one) => itemsIn(one))]
      for (const el of new Set(stop)) running.get(el)?.stop()
    }
    const items = itemsIn(root, [...before.held, ...shifted])
    // Read everything, then write: where each is laid out now, whatever of ours moves it.
    const to = items.map((el) => running.get(el)?.place() ?? el.getBoundingClientRect())
    const came = items.filter((el) => !before.stood.has(el.dataset.move!))
    // What is still here, in a room that moved too: only what is nowhere now went.
    const keys = new Set(itemsIn(root, before.held).map((el) => el.dataset.move!))
    const went = [...before.stood].filter(([key, was]) => !keys.has(key) && !inShifted(was)).map(([, was]) => was)
    const reduced = reducedMotion()
    const goes = items.map((el, i) => {
      const was = before.stood.get(el.dataset.move!)
      // Out of a room that moved: it went with it.
      if (was === undefined || inShifted(was)) return null
      // Drawn again elsewhere mid-journey: the old one's journey ends, and this one sets out from where it showed.
      if (was.el !== el) running.get(was.el)?.stop()
      const now = running.get(el)
      // On its way to where it is laid out already: it carries on.
      if (now !== undefined && same(now.to, to[i]!)) return null
      now?.stop()
      if (was.el !== el && seen(el)) return null
      const from = was.rect
      if (reduced || !moved(from, to[i]!) || resized(from, to[i]!) || (offscreen(from) && offscreen(to[i]!))) return null
      return { el, from, to: to[i]!, again: was.el !== el, far: Math.hypot(from.left - to[i]!.left, from.top - to[i]!.top) }
    })
    const furthest = Math.max(0, ...goes.map((one) => one?.far ?? 0))
    for (const one of goes) {
      if (one === null) continue
      if (one.again) travel(this.own, one.el, one.from, one.to)
      else slide(this.own, one.el, one.from, one.to, one.far === furthest)
    }
    if (came.length <= FRESH) for (const el of came) if (!seen(el)) enter(el, this.props.enter ?? 'rise', reduced)
    if (went.length <= FRESH)
      for (const was of went)
        if (!was.el.isConnected && was.list?.isConnected === true) leave(this.own, was.el, was.rect, was.size, reduced)
  }

  override render() {
    return <Outer.Provider value={this.outer}>{this.props.children}</Outer.Provider>
  }
}

/* ——— What it reads ——— */

/** Whether anything can move here: the browser animates, and the list shows. */
const moves = (root: HTMLElement) => typeof root.animate === 'function' && (root.checkVisibility?.() ?? true)

/** Its items, each key once, the first in the document's order, but those in a list held still. */
const itemsIn = (root: HTMLElement, held: ReadonlyArray<HTMLElement> = []) => {
  const seen = new Set<string>()
  return [...root.querySelectorAll<HTMLElement>('[data-move]')].filter((el) => {
    const key = el.dataset.move!
    if (seen.has(key) || held.some((list) => list.contains(el))) return false
    seen.add(key)
    return true
  })
}

/** Whether it has come to where it is drawn before: nothing travels it there or brings it in again. */
const seen = (el: HTMLElement) => el.hasAttribute('data-move-seen')

const listOf = (el: HTMLElement) => {
  const parent = el.parentElement
  return parent !== null && parent.tagName === 'LI' && parent.childElementCount === 1 ? parent.parentElement : parent
}

const moved = (from: DOMRect, to: DOMRect) => Math.abs(from.left - to.left) >= 0.5 || Math.abs(from.top - to.top) >= 0.5
const same = (one: DOMRect, other: DOMRect) => !moved(one, other)
const resized = (from: DOMRect, to: DOMRect) => Math.abs(from.width - to.width) >= 1
const changed = (from: DOMRect, to: DOMRect) => moved(from, to) || resized(from, to) || Math.abs(from.height - to.height) >= 1
const exactly = (one: DOMRect, other: DOMRect) =>
  one.left === other.left && one.top === other.top && one.width === other.width && one.height === other.height
const offscreen = (r: DOMRect) => r.bottom < 0 || r.right < 0 || r.top > window.innerHeight || r.left > window.innerWidth

const clear = (color: string) => color === 'transparent' || color === 'rgba(0, 0, 0, 0)'
/** The first background behind it, for a see-through row that passes others. */
const backdrop = (el: Element) => {
  for (let at = el.parentElement; at !== null; at = at.parentElement) {
    const color = getComputedStyle(at).backgroundColor
    if (color !== '' && !clear(color)) return color
  }
  return 'var(--paper)'
}

/** How far a `translate` of ours has it from its place. */
const translated = (el: Element) => {
  const [x = 0, y = 0] = getComputedStyle(el)
    .translate.split(' ')
    .map((one) => Number.parseFloat(one) || 0)
  return { x, y }
}
const shift = (r: DOMRect, x: number, y: number) => new DOMRect(r.left + x, r.top + y, r.width, r.height)
/**
 * How much bigger it shows than it is laid out, across and down: what is
 * read of the page is in the window's px, a `translate` of ours in its own.
 * Within the app, 1; drawn smaller as a picture of the app (a page shows the
 * screen scaled down), a move read on the page is that much shorter in its
 * own px, and slid by the page's px it would overshoot and jump back. What
 * the item itself is scaled by, still growing in, is no part of that: its
 * `translate` goes by the page's px around it.
 */
const scaleOf = (el: HTMLElement, r: DOMRect) => {
  const [across = 1, down = across] = getComputedStyle(el)
    .scale.split(' ')
    .map((one) => Number.parseFloat(one) || 1)
  return {
    x: el.offsetWidth > 0 ? r.width / (el.offsetWidth * across) : 1,
    y: el.offsetHeight > 0 ? r.height / (el.offsetHeight * down) : 1,
  }
}

interface Size {
  readonly w: number
  readonly h: number
}
const sizeOf = (el: HTMLElement): Size => ({ w: el.offsetWidth, h: el.offsetHeight })

/* ——— Where copies are drawn: above the page, below its dialogs, to the eye alone ——— */

let shelf: HTMLElement | null = null
const layer = () => {
  if (shelf?.isConnected === true) return shelf
  shelf = document.createElement('div')
  shelf.className = 'ch-root'
  shelf.setAttribute('aria-hidden', 'true')
  shelf.inert = true
  Object.assign(shelf.style, { position: 'fixed', inset: '0', zIndex: 'var(--z-float)', pointerEvents: 'none', overflow: 'hidden' })
  document.body.append(shelf)
  return shelf
}

/**
 * Lays it in the layer where `at` is, keyed by nothing and naming nothing, and says how much it is scaled there. Drawn
 * smaller than it is laid out (a picture of the app, scaleOf), it is laid out at its own size, `size`, and scaled about
 * its middle to `at`: laid out at `at`'s, its words would wrap and its parts be cut as they never are where it lands.
 */
const lay = (el: HTMLElement, at: DOMRect, size: Size) => {
  el.removeAttribute('data-move')
  for (const named of [el, ...el.querySelectorAll('[id]')]) named.removeAttribute('id')
  const k = put(el, at, size)
  layer().append(el)
  return k
}

/** Puts it there within the layer (lay), as again where that moved. */
const put = (el: HTMLElement, at: DOMRect, size: Size) => {
  const k = { x: size.w > 0 ? at.width / size.w : 1, y: size.h > 0 ? at.height / size.h : 1 }
  // Laid out as it shows, to the px's rounding: the app's own, at 1.
  const drawn = Math.abs(k.x - 1) >= 0.02 || Math.abs(k.y - 1) >= 0.02
  const w = drawn ? size.w : at.width
  const h = drawn ? size.h : at.height
  Object.assign(el.style, {
    position: 'absolute',
    left: `${at.left + (at.width - w) / 2}px`,
    top: `${at.top + (at.height - h) / 2}px`,
    width: `${w}px`,
    height: `${h}px`,
    margin: '0',
    boxSizing: 'border-box',
    ...(drawn ? { scale: `${k.x} ${k.y}` } : {}),
  })
  return drawn ? k : { x: 1, y: 1 }
}

/* ——— What it does ——— */

interface Running {
  /** Where it is going. */
  readonly to: DOMRect
  /** Where it shows now. */
  readonly shown: () => DOMRect
  /** Where it is laid out now, without us. */
  readonly place: () => DOMRect
  readonly stop: () => void
}

/** What of ours is moving each item. */
const running = new Map<HTMLElement, Running>()

/** The item of `root` that shows at a point while its copy travels there, and where it shows: it is unseen in its own place till then. */
export const travellingAt = (root: HTMLElement, x: number, y: number) => {
  for (const [el, one] of [...running].toReversed()) {
    if (el.style.visibility !== 'hidden' || !root.contains(el)) continue
    const shown = one.shown()
    if (x >= shown.left && x <= shown.right && y >= shown.top && y <= shown.bottom) return { el, shown }
  }
  return null
}

/** What a ListMotion set moving, each put away by calling it. */
type Own = Set<() => void>

const journey = (own: Own, el: HTMLElement, one: Animation, ran: Omit<Running, 'stop'>, done: () => void) => {
  // Stopped, it puts back what it changed at once: its cancel event comes later, after the next move began.
  const stop = () => {
    end()
    one.cancel()
  }
  const end = () => {
    own.delete(stop)
    if (running.get(el)?.to !== ran.to) return
    running.delete(el)
    done()
  }
  own.add(stop)
  running.set(el, { ...ran, stop })
  one.addEventListener('finish', end)
  one.addEventListener('cancel', end)
}

/** Slides from where it stood; the one going furthest rides above the rest, each with what is behind it. */
const slide = (own: Own, el: HTMLElement, from: DOMRect, to: DOMRect, above: boolean) => {
  const was = { background: el.style.background, zIndex: el.style.zIndex, position: el.style.position }
  if (clear(getComputedStyle(el).backgroundColor)) el.style.background = backdrop(el)
  if (getComputedStyle(el).position === 'static') el.style.position = 'relative'
  el.style.zIndex = above ? '2' : '1'
  const k = scaleOf(el, to)
  const one = el.animate(
    [{ translate: `${(from.left - to.left) / k.x}px ${(from.top - to.top) / k.y}px` }, { translate: '0px 0px' }],
    MOTION.move,
  )
  journey(
    own,
    el,
    one,
    {
      to,
      shown: () => el.getBoundingClientRect(),
      place: () => {
        const by = translated(el)
        const shown = el.getBoundingClientRect()
        const at = scaleOf(el, shown)
        return shift(shown, -by.x * at.x, -by.y * at.y)
      },
    },
    () => Object.assign(el.style, was),
  )
}

/**
 * Travels from where it stood, as a copy above the page, while it waits unseen in its new place. That place may move
 * meanwhile, as a board's lane does that widens: the copy goes with it, so it lands where the item shows.
 */
const travel = (own: Own, el: HTMLElement, from: DOMRect, to: DOMRect) => {
  const twin = el.cloneNode(true) as HTMLElement
  lay(twin, to, sizeOf(el))
  if (clear(getComputedStyle(el).backgroundColor)) twin.style.background = backdrop(el)
  const hidden = el.style.visibility
  el.style.visibility = 'hidden'
  const one = twin.animate([{ translate: `${from.left - to.left}px ${from.top - to.top}px` }, { translate: '0px 0px' }], MOTION.move)
  let at = to
  const follow = () => {
    const now = el.getBoundingClientRect()
    // Nowhere while its lane is folded away: the copy stays where it was going.
    if (now.width > 0 && !exactly(at, now)) put(twin, (at = now), sizeOf(el))
    frame = requestAnimationFrame(follow)
  }
  let frame = requestAnimationFrame(follow)
  journey(own, el, one, { to, shown: () => twin.getBoundingClientRect(), place: () => el.getBoundingClientRect() }, () => {
    cancelAnimationFrame(frame)
    twin.remove()
    el.style.visibility = hidden
  })
}

const enter = (el: HTMLElement, how: ListEnter, reduced: boolean) => {
  if (reduced) return void el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: MOTION.exit.duration, easing: 'linear' })
  const from = how === 'rise' ? { opacity: 0, translate: '0px 6px', scale: String(SCALE.pop) } : { opacity: 0, scale: '0.9' }
  el.animate([from, { opacity: 1, translate: '0px 0px', scale: '1' }], MOTION.enter)
}

/** Fades where it stood: no longer the page's, it is its own copy. */
const leave = (own: Own, el: HTMLElement, at: DOMRect, size: Size, reduced: boolean) => {
  // A move of ours under way puts back what it changed now, not later over the copy.
  running.get(el)?.stop()
  for (const one of el.getAnimations()) one.cancel()
  const k = lay(el, at, size)
  // It shrinks a little as it goes, from the scale it is drawn at.
  const pop = k.x === 1 && k.y === 1 ? String(SCALE.pop) : `${k.x * SCALE.pop} ${k.y * SCALE.pop}`
  const one = el.animate(
    reduced ? [{ opacity: 1 }, { opacity: 0 }] : [{ opacity: 1 }, { opacity: 0, scale: pop }],
    reduced ? { duration: MOTION.exit.duration, easing: 'linear' } : MOTION.exit,
  )
  const gone = () => {
    own.delete(gone)
    el.remove()
  }
  own.add(gone)
  one.addEventListener('finish', gone)
  one.addEventListener('cancel', gone)
}
