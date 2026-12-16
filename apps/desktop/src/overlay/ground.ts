import './groundLocale'

import { words } from '@althar/words'

import type { Box, Picked } from '../main/browser/picked'
import { BOARD_SCALES, type BoardFormat, boardFormats, drawsAt, pixelsOf } from './boardDownload'
import { controlsIn } from './controls'
import { describe } from './describe'

/*
 * The ground of a canvas of boards (ADR-104): designs laid side by side on
 * pages, as a design tool lays out frames. The main process loads Althar's
 * own empty page at the version's `.althar/boards.html` in the canvas's view
 * and runs this in an isolated world of it, never in the page's own: it
 * builds each board as a frame of the canvas's own file at the size its
 * agent gave it, and moves and scales them all as one, so the canvas pans
 * and zooms. The boards are the canvas's origin, so this world reaches into
 * each to point at a part of it, while their scripts never see this world.
 *
 * It shows every board of a page, every page at once (a row each), or one
 * board at a time, fitted. Its tools: pointing at a part of a board (the
 * part is outlined and named; a press takes it, for the person to say what
 * they think in Althar's window, over a picture of it), moving around by
 * dragging, and using the boards as the pages they are. With any of them, a
 * drag with the middle button (which the main process hears first), or with
 * the left one and the space bar held, moves around from wherever it starts,
 * and presses nothing. Comments already made on parts show as numbered pins. The
 * board under the pointer has a small download button at the end of its name,
 * over it, for that board alone (src/overlay/boardDownload.ts); the main
 * process draws it and says how that went (`downloaded`). What changes, and
 * what the person took or pressed, the main process hears by asking `next`,
 * which answers once there is news.
 */

export interface GroundBoard {
  readonly name: string
  readonly file: string
  readonly width: number
  readonly height: number
}

export interface GroundPage {
  readonly name: string
  readonly boards: ReadonlyArray<GroundBoard>
}

/** Every board of a page (or of every page), or one board at a time. */
export type GroundView = 'every' | 'one'

/** Pointing at a part, moving around, or using the boards as pages. */
export type GroundTool = 'point' | 'hand' | 'use'

/** A board by its page's place and its own on that page. */
export interface GroundAt {
  readonly page: number
  readonly board: number
}

export interface GroundState {
  readonly view: GroundView
  /** The page shown, by its place; -1 for every page at once. */
  readonly page: number
  /** The board one at a time shows, which is also the one chosen while every board shows. */
  readonly board: GroundAt
  readonly zoom: number
  readonly tool: GroundTool
}

/** A comment's pin, on the part of a board it was made on. */
export interface GroundPin {
  readonly n: number
  readonly page: string
  readonly board: string
  readonly selector: string
  /** Answered by an agent: drawn quieter. */
  readonly answered: boolean
  /** Still in the person's message, not sent: drawn as a draft. */
  readonly draft: boolean
}

/** A part found on a board: as the overlay describes it, inside its board, and where it shows on the ground. */
export interface GroundPart {
  readonly page: string
  readonly board: string
  readonly picked: Picked
  /** Its box on the ground, in the view's pixels. */
  readonly at: Box
}

export type GroundEvent =
  | ({ readonly kind: 'pointed' } & GroundPart)
  | { readonly kind: 'pin'; readonly n: number }
  /** A key the window acts on, pressed while the canvas has the keyboard. */
  /** Open, close and comment are its chip's, beside a conversation: the artifact itself, closing it, a comment on all of it. */
  | { readonly kind: 'key'; readonly key: 'escape' | 'older' | 'newer' | 'open' | 'close' | 'comment' }
  /** One board to download, as a format at a scale: the place to save it is asked for at once. */
  | { readonly kind: 'download'; readonly page: number; readonly board: number; readonly format: BoardFormat; readonly scale: number }

/** What has happened since the news last asked for: the state now, and what the person did. */
export interface GroundNews {
  readonly seq: number
  readonly state: GroundState
  readonly events: ReadonlyArray<GroundEvent>
}

export interface GroundChange {
  readonly view?: GroundView
  readonly page?: number
  readonly board?: GroundAt
  /** The board before or after the one shown, through every page. */
  readonly step?: -1 | 1
  readonly zoom?: number | 'fit' | 'in' | 'out'
  readonly tool?: GroundTool
  /**
   * Beside a conversation, its chip beside the zoom: the canvas's name, and whether it takes a comment on all of it there
   * (its Open, close and Comment told as keys); null for none.
   */
  readonly chip?: { readonly title: string; readonly comment: boolean } | null
}

export interface Ground {
  /** Lays out a canvas's pages, as it shows them; called again on every load of its page. */
  readonly start: (pages: ReadonlyArray<GroundPage>, state: Partial<GroundState>) => GroundNews
  readonly set: (change: GroundChange) => GroundNews
  /** The news after `seq`: at once where there is some, else once there is, or after a while with the state as it is. */
  readonly next: (seq: number) => Promise<GroundNews>
  /** Draws these pins in place of those drawn; returns the numbers of those whose parts are on their boards. */
  readonly pins: (pins: ReadonlyArray<GroundPin>) => ReadonlyArray<number>
  /** A part of a board found again and brought into view, or null where it isn't there. */
  readonly find: (page: string, board: string, selector: string) => GroundPart | null
  /** Takes away the outline of what was taken: its comment is written, or set aside. */
  readonly clear: () => void
  /** The middle button's drag: how far it has gone from where it was pressed, in the view's pixels; null as it is let go. */
  readonly hold: (by: { readonly x: number; readonly y: number } | null) => void
  /** How a board's download went: saved or called off (null), or why it failed. */
  readonly downloaded: (at: GroundAt, why: string | null) => void
}

/** Room between boards, in the boards' own pixels; and round what is fitted, in the view's. */
const GAP = 96
const PAD = 56
/** Room over a line of boards for their names, and over a page for its name, in the view's pixels. */
const NAME_ROOM = 34
const PAGE_ROOM = 84
const MIN_ZOOM = 0.02
const MAX_ZOOM = 4
/** Below this, the boards' names would be smaller than the boards: they go, and the pages' names stay. */
const NAMES_FROM = 0.06
/** The download button's side, and its room from the board, in the view's pixels. */
const BUTTON = 26
const BUTTON_GAP = 4
/** How long `next` waits with nothing new before it answers all the same, so a reload never leaves it waiting. */
const QUIET_MS = 20_000

const VIOLET = '#7a3ff0'

const PICTURE = /\.(png|jpe?g|gif|webp|avif)$/i

/** Where a press is the board's own even with the space bar held: a field it types in, or a control it presses. */
const SPACE_IS_THEIRS =
  'input, textarea, select, button, summary, video, audio, [contenteditable]:not([contenteditable="false"]), [role="button"]'

/** A board's file as an address beside the ground's own page, which is under `.althar/`. */
const addressOf = (file: string) => `../${file.split('/').map(encodeURIComponent).join('/')}`

const STYLE = `
  html, body { margin: 0; height: 100%; overflow: hidden; background: var(--n-1, #f3efe8); }
  body { font-family: var(--font, system-ui, sans-serif); -webkit-font-smoothing: antialiased; user-select: none; }
  .althar-world { position: absolute; left: 0; top: 0; transform-origin: 0 0; }
  .althar-board { position: absolute; background: #fff; box-shadow: 0 0 0 calc(1px / var(--z)) var(--line-2, rgba(0,0,0,.12)); }
  .althar-board[data-chosen] { box-shadow: 0 0 0 calc(2px / var(--z)) ${VIOLET}; }
  .althar-board > iframe, .althar-board > img { display: block; width: 100%; height: 100%; border: 0; background: #fff; }
  .althar-board > img { object-fit: contain; }
  .althar-name { position: absolute; left: 0; bottom: 100%; box-sizing: border-box; transform-origin: 0 100%;
    width: calc(var(--w) * var(--z) * 1px); transform: scale(calc(1 / var(--z))); padding-bottom: 7px; padding-right: 32px;
    display: flex; gap: 8px; align-items: baseline; white-space: nowrap; font-size: 12px; line-height: 16px; color: var(--t-2, #555); }
  .althar-name b { font-weight: 500; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .althar-name span { color: var(--t-4, #999); font-variant-numeric: tabular-nums; flex: none; }
  .althar-board[data-chosen] .althar-name { color: ${VIOLET}; }
  .althar-board[data-narrow] .althar-name span { display: none; }
  .althar-row-name { position: absolute; left: 0; transform-origin: 0 100%; transform: scale(calc(1 / var(--z)));
    font-size: 15px; line-height: 20px; font-weight: 600; color: var(--t-1, #222); white-space: nowrap; cursor: pointer; }
  .althar-row-name:hover { color: ${VIOLET}; }
  [data-small] .althar-name { display: none; }
  .althar-catch { position: fixed; inset: 0; cursor: default; }
  .althar-catch[data-tool='point'] { cursor: crosshair; }
  .althar-catch[data-tool='hand'], .althar-catch[data-moving] { cursor: grab; }
  .althar-catch[data-dragging] { cursor: grabbing; }
  html[data-panning], html[data-panning] * { cursor: grabbing !important; }
  .althar-catch[data-tool='use']:not([data-moving]):not([data-dragging]) { pointer-events: none; }
  .althar-controls { position: fixed; inset: 0; pointer-events: none; z-index: 1; }
  [hidden] { display: none !important; }
`

const OVERLAY = `
  :host { all: initial !important; position: fixed !important; inset: 0 !important; z-index: 2147483647 !important;
    pointer-events: none !important; display: block !important; contain: strict !important; }
  .outline { position: fixed; box-sizing: border-box; border: 2px solid ${VIOLET}; border-radius: 3px;
    background: rgba(122, 63, 240, 0.08); pointer-events: none; }
  .outline.taken { background: rgba(122, 63, 240, 0.14); }
  .name { position: fixed; padding: 2px 6px; border-radius: 4px; background: ${VIOLET}; color: #fff;
    font: 500 11px/16px 'JetBrains Mono Variable', 'JetBrains Mono', ui-monospace, Menlo, monospace; white-space: nowrap; pointer-events: none; }
  .name span { opacity: 0.72; margin-left: 6px; }
  .pin { position: fixed; box-sizing: border-box; width: 22px; height: 22px; border-radius: 11px; border: 2px solid #fff;
    background: ${VIOLET}; color: #fff; font: 600 11px/18px 'Inter Variable', Inter, system-ui, sans-serif; text-align: center;
    pointer-events: auto; cursor: pointer; box-shadow: 0 1px 3px rgba(0, 0, 0, 0.3); font-variant-numeric: tabular-nums; }
  .pin.answered { background: #8b8478; }
  .pin.draft { background: #fff; color: ${VIOLET}; border-color: ${VIOLET}; }
  :host([data-panning]) .pin { cursor: grabbing; }
  [hidden] { display: none !important; }
`

/** What a press on a board takes: the part the design names, where it names one; else the nearest element with words, or a small one. */
const pickable = (target: Element | null): Element | null => {
  const named = target?.closest('[data-part]')
  if (named !== null && named !== undefined) return named
  let at = target
  while (at !== null && at.tagName !== 'BODY' && at.tagName !== 'HTML') {
    const box = at.getBoundingClientRect()
    const words = (at.textContent ?? '').trim()
    if (box.width > 24 && box.height > 14 && (words !== '' || box.width < 400)) return at
    at = at.parentElement
  }
  return target
}

const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value))

interface Placed {
  readonly page: number
  readonly board: number
  readonly def: GroundBoard
  readonly x: number
  readonly y: number
  readonly node: HTMLElement
  readonly frame: HTMLIFrameElement | HTMLImageElement
}

const install = (): Ground => {
  const style = document.createElement('style')
  style.textContent = STYLE
  const world = document.createElement('div')
  world.className = 'althar-world'
  const catcher = document.createElement('div')
  catcher.className = 'althar-catch'
  const host = document.createElement('althar-ground')
  const root = host.attachShadow({ mode: 'closed' })
  const overlayStyle = document.createElement('style')
  overlayStyle.textContent = OVERLAY
  const outline = document.createElement('div')
  outline.className = 'outline'
  outline.hidden = true
  const name = document.createElement('div')
  name.className = 'name'
  name.hidden = true
  const pinLayer = document.createElement('div')
  root.append(overlayStyle, outline, name, pinLayer)
  // The controls float over the boards and the catcher, in the kit's type; its menus open on the body, over them.
  const layer = document.createElement('div')
  layer.className = 'althar-controls ch-root'
  document.body.classList.add('ch-root')

  /* Kept in the page: a board that rewrites its parent's document can take them out with it. */
  const mounted = () => {
    if (!style.isConnected) document.head.append(style)
    if (!world.isConnected) document.body.append(world)
    if (!catcher.isConnected) document.body.append(catcher)
    if (!layer.isConnected) document.body.append(layer)
    if (!host.isConnected) document.documentElement.append(host)
  }

  let pages: ReadonlyArray<GroundPage> = []
  let placed: ReadonlyArray<Placed> = []
  let state: GroundState = { view: 'every', page: 0, board: { page: 0, board: 0 }, zoom: 1, tool: 'point' }
  let pan = { x: 0, y: 0 }
  /* Fitted since it was last moved: a view that grows or shrinks fits again. */
  let fitted = true
  /* Whether the person has chosen a board yet: only then is it marked. */
  let picked = false
  let seq = 0
  let events: Array<{ readonly seq: number; readonly event: GroundEvent }> = []
  let waiting: Array<() => void> = []
  let pins: ReadonlyArray<GroundPin & { readonly node: HTMLElement }> = []
  /* The part under the pointer, the one outlined (it, or one of its parents after widening), and the one taken. */
  let under: { readonly placed: Placed; readonly element: Element } | null = null
  let outlined: { readonly placed: Placed; readonly element: Element } | null = null
  let taken: { readonly placed: Placed; readonly element: Element } | null = null
  let frame = 0
  let spaceHeld = false
  /*
   * One board's download: the board under the pointer (its name over it included), the one whose menu is open, the
   * format last chosen, and a download under way or failed, which keeps its button on its board until it is done.
   */
  let hovered: GroundAt | null = null
  /* Where the download button last showed, in the view's pixels; null where none does. */
  let button: { readonly x: number; readonly y: number } | null = null
  let menuOn: GroundAt | null = null
  let format: BoardFormat = 'png'
  let fetching: { readonly at: GroundAt; readonly format: BoardFormat; readonly scale: number } | null = null
  let failure: { readonly at: GroundAt; readonly why: string; readonly format: BoardFormat; readonly scale: number } | null = null

  const news = (): GroundNews => ({ seq, state, events: [] })
  /* Drawn again as the ground changes; made once `set` is. */
  let showControls = () => {}
  /* Beside a conversation, what its chip shows; null for none. */
  let chip: { readonly title: string; readonly comment: boolean } | null = null
  const changed = () => {
    showControls()
    seq += 1
    const ready = waiting
    waiting = []
    for (const wake of ready) wake()
  }
  const tell = (event: GroundEvent) => {
    seq += 1
    events.push({ seq, event })
    if (events.length > 40) events = events.slice(-40)
    changed()
  }

  const all = () => pages.flatMap((page, p) => page.boards.map((def, b) => ({ page: p, board: b, def })))
  const exists = (at: GroundAt) => pages[at.page]?.boards[at.board] !== undefined

  /** The room fitting has: the view, less its margin and the names over the boards. */
  const above = () => (state.view === 'every' && state.page === -1 && pages.length > 1 ? PAGE_ROOM : 28)
  const room = () => ({ width: Math.max(1, window.innerWidth - PAD * 2), height: Math.max(1, window.innerHeight - PAD * 2 - above()) })

  /**
   * Where each board goes, its page's boards in lines of `columns`, a page
   * under the one before, with room over each line for the boards' names and
   * over each page for its own, at the zoom they will be seen at.
   */
  const arrange = (
    sections: ReadonlyArray<{ readonly page: number; readonly boards: ReadonlyArray<number> }>,
    columns: number,
    zoom: number,
  ) => {
    const spots: Array<{ readonly page: number; readonly board: number; readonly x: number; readonly y: number }> = []
    const titles: Array<{ readonly page: number; readonly y: number }> = []
    const between = Math.max(GAP, NAME_ROOM / zoom)
    const titled = sections.length > 1
    let y = 0
    let right = 0
    for (const [at, section] of sections.entries()) {
      const page = pages[section.page]
      if (page === undefined) continue
      if (titled) {
        if (at > 0) y += Math.max(GAP * 2, (PAGE_ROOM + NAME_ROOM) / zoom)
        titles.push({ page: section.page, y })
      }
      for (let start = 0; start < section.boards.length; start += columns) {
        if (start > 0) y += between
        let x = 0
        let tallest = 0
        for (const board of section.boards.slice(start, start + columns)) {
          const def = page.boards[board]
          if (def === undefined) continue
          spots.push({ page: section.page, board, x, y })
          x += def.width + GAP
          tallest = Math.max(tallest, def.height)
        }
        right = Math.max(right, x - GAP)
        y += tallest
      }
    }
    return { spots, titles, width: Math.max(1, right), height: Math.max(1, y) }
  }

  /** The lines the boards go in: as many to a line as shows them largest in the view, at least one. */
  const plan = (sections: ReadonlyArray<{ readonly page: number; readonly boards: ReadonlyArray<number> }>) => {
    const most = Math.max(1, ...sections.map((one) => one.boards.length))
    const space = room()
    const zoomOf = (box: { readonly width: number; readonly height: number }) =>
      clamp(Math.min(space.width / box.width, space.height / box.height, 1), MIN_ZOOM, MAX_ZOOM)
    let best: { readonly made: ReturnType<typeof arrange>; readonly zoom: number } | null = null
    for (let columns = 1; columns <= most; columns += 1) {
      // Twice: the room for names depends on the zoom, which depends on the room.
      const first = arrange(sections, columns, zoomOf(arrange(sections, columns, 1)))
      const zoom = zoomOf(first)
      const made = arrange(sections, columns, zoom)
      if (best === null || zoomOf(made) > best.zoom + 1e-4) best = { made, zoom: zoomOf(made) }
    }
    return best?.made ?? arrange(sections, 1, 1)
  }

  /** The boards shown and where each is in the world: a page's, every page's, or the one board. */
  const layout = () => {
    world.replaceChildren()
    const made: Array<Placed> = []
    const sections =
      state.view === 'one'
        ? [{ page: state.board.page, boards: [state.board.board] }]
        : (state.page === -1 ? pages.map((_, p) => p) : [clamp(state.page, 0, pages.length - 1)]).map((p) => ({
            page: p,
            boards: (pages[p]?.boards ?? []).map((_, b) => b),
          }))
    const { spots, titles } = plan(sections)
    for (const title of titles) {
      const node = document.createElement('div')
      node.className = 'althar-row-name'
      node.textContent = pages[title.page]?.name ?? ''
      node.dataset.page = String(title.page)
      node.style.top = `${title.y}px`
      node.style.translate = '0 calc(-100% - 34px / var(--z))'
      world.append(node)
    }
    for (const spot of spots) {
      const def = pages[spot.page]?.boards[spot.board]
      if (def === undefined) continue
      const node = document.createElement('div')
      node.className = 'althar-board'
      node.style.cssText = `left:${spot.x}px;top:${spot.y}px;width:${def.width}px;height:${def.height}px;--w:${def.width}`
      const label = document.createElement('div')
      label.className = 'althar-name'
      const title = document.createElement('b')
      title.textContent = def.name
      const size = document.createElement('span')
      size.textContent = `${def.width} × ${def.height}`
      label.append(title, size)
      const content = PICTURE.test(def.file) ? document.createElement('img') : document.createElement('iframe')
      // Each page a board loads hears the space bar pressed in it.
      if (content instanceof HTMLIFrameElement) content.addEventListener('load', () => listenIn(content))
      content.src = addressOf(def.file)
      if (content instanceof HTMLIFrameElement) content.title = def.name
      else content.alt = def.name
      node.append(label, content)
      world.append(node)
      made.push({ page: spot.page, board: spot.board, def, x: spot.x, y: spot.y, node, frame: content })
    }
    placed = made
    chosen()
  }

  const chosen = () => {
    for (const one of placed)
      one.node.toggleAttribute(
        'data-chosen',
        picked && state.view === 'every' && one.page === state.board.page && one.board === state.board.board,
      )
  }

  const bounds = () => {
    let left = Number.POSITIVE_INFINITY
    let top = Number.POSITIVE_INFINITY
    let right = Number.NEGATIVE_INFINITY
    let bottom = Number.NEGATIVE_INFINITY
    for (const one of placed) {
      left = Math.min(left, one.x)
      top = Math.min(top, one.y)
      right = Math.max(right, one.x + one.def.width)
      bottom = Math.max(bottom, one.y + one.def.height)
    }
    return placed.length === 0 ? { left: 0, top: 0, width: 1, height: 1 } : { left, top, width: right - left, height: bottom - top }
  }

  const apply = () => {
    world.style.transform = `translate(${pan.x}px, ${pan.y}px) scale(${state.zoom})`
    world.style.setProperty('--z', String(state.zoom))
    world.toggleAttribute('data-small', state.zoom < NAMES_FROM)
    // A board too narrow on screen for its name and its size keeps its name.
    for (const one of placed) one.node.toggleAttribute('data-narrow', one.def.width * state.zoom < 260)
    redraw()
    showControls()
  }

  /** Fits what shows into the view, with room for the names over it; never larger than its own size. */
  const fit = () => {
    const box = bounds()
    const space = room()
    const zoom = clamp(Math.min(space.width / box.width, space.height / box.height, 1), MIN_ZOOM, MAX_ZOOM)
    state = { ...state, zoom }
    pan = {
      x: (window.innerWidth - box.width * zoom) / 2 - box.left * zoom,
      y: (window.innerHeight - box.height * zoom) / 2 - box.top * zoom + above() / 2,
    }
    fitted = true
    apply()
  }

  /** Zooms to `zoom`, keeping the point at `about` (in the view's pixels) where it is. */
  const zoomTo = (zoom: number, about = { x: window.innerWidth / 2, y: window.innerHeight / 2 }) => {
    const next = clamp(zoom, MIN_ZOOM, MAX_ZOOM)
    const worldX = (about.x - pan.x) / state.zoom
    const worldY = (about.y - pan.y) / state.zoom
    pan = { x: about.x - worldX * next, y: about.y - worldY * next }
    state = { ...state, zoom: next }
    fitted = false
    apply()
    changed()
  }

  const ZOOMS = [0.05, 0.1, 0.25, 0.5, 0.75, 1, 1.5, 2, 4]

  /** The board and the part of it under a point of the view, where there is one. */
  const at = (x: number, y: number): { readonly placed: Placed; readonly element: Element } | null => {
    const wx = (x - pan.x) / state.zoom
    const wy = (y - pan.y) / state.zoom
    const one = placed.find((p) => wx >= p.x && wx < p.x + p.def.width && wy >= p.y && wy < p.y + p.def.height)
    if (one === undefined) return null
    if (one.frame instanceof HTMLImageElement) return { placed: one, element: one.frame }
    const inside = one.frame.contentDocument
    const element = inside?.elementFromPoint(wx - one.x, wy - one.y) ?? null
    return { placed: one, element: pickable(element) ?? one.frame }
  }

  /** A part's box on the ground: its box in its board, moved and scaled as the board is. */
  const boxOf = (part: { readonly placed: Placed; readonly element: Element }): Box => {
    const inner =
      part.element === part.placed.frame
        ? new DOMRect(0, 0, part.placed.def.width, part.placed.def.height)
        : part.element.getBoundingClientRect()
    return {
      x: pan.x + (part.placed.x + inner.x) * state.zoom,
      y: pan.y + (part.placed.y + inner.y) * state.zoom,
      width: inner.width * state.zoom,
      height: inner.height * state.zoom,
    }
  }

  /** A part as a comment carries it: described inside its board (a picture's board is its whole picture). */
  const partOf = (part: { readonly placed: Placed; readonly element: Element }): GroundPart => {
    const { placed: one, element } = part
    const page = pages[one.page]?.name ?? ''
    const box = boxOf(part)
    const picked: Picked =
      element === one.frame || !(one.frame instanceof HTMLIFrameElement) || one.frame.contentWindow === null
        ? {
            selector: ':root',
            label: words.main.processes.overlay.wholeBoard,
            text: '',
            rect: { x: 0, y: 0, width: one.def.width, height: one.def.height },
            font: '',
            colour: '',
            background: '',
            page: { width: one.def.width, height: one.def.height },
          }
        : describe(element, one.frame.contentWindow)
    return { page, board: one.def.name, picked, at: box }
  }

  const draw = () => {
    frame = 0
    mounted()
    const shown = taken ?? (state.tool === 'point' && !spaceHeld && drag === null ? outlined : null)
    if (shown !== null && shown.element.isConnected) {
      const box = boxOf(shown)
      Object.assign(outline.style, { left: `${box.x}px`, top: `${box.y}px`, width: `${box.width}px`, height: `${box.height}px` })
      outline.classList.toggle('taken', taken !== null)
      outline.hidden = false
      if (taken === null) {
        const inside = shown.element.getBoundingClientRect()
        name.textContent = shown.element === shown.placed.frame ? shown.placed.def.name : partOf(shown).picked.label
        const size = document.createElement('span')
        size.textContent = `${Math.round(inside.width)} × ${Math.round(inside.height)}`
        name.append(size)
        name.hidden = false
        const above = box.y - 22 >= 4
        Object.assign(name.style, {
          left: `${clamp(box.x, 4, window.innerWidth - name.offsetWidth - 4)}px`,
          top: `${above ? box.y - 22 : Math.min(box.y + box.height + 4, window.innerHeight - 22)}px`,
        })
      } else name.hidden = true
    } else {
      outline.hidden = true
      name.hidden = true
    }
    for (const pin of pins) {
      const one = placed.find((p) => pages[p.page]?.name === pin.page && p.def.name === pin.board)
      const element = one === undefined ? null : elementIn(one, pin.selector)
      if (one === undefined || element === null) {
        pin.node.hidden = true
        continue
      }
      const box = boxOf({ placed: one, element })
      pin.node.hidden = box.y + box.height < 0 || box.y > window.innerHeight || box.x > window.innerWidth || box.x + box.width < 0
      pin.node.style.left = `${clamp(box.x + box.width - 11, 2, window.innerWidth - 24)}px`
      pin.node.style.top = `${clamp(box.y - 11, 2, window.innerHeight - 24)}px`
    }
  }
  const redraw = () => {
    if (frame === 0) frame = requestAnimationFrame(draw)
  }

  const elementIn = (one: Placed, selector: string): Element | null => {
    if (selector === ':root' || !(one.frame instanceof HTMLIFrameElement)) return one.frame
    try {
      return one.frame.contentDocument?.querySelector(selector) ?? null
    } catch {
      return null
    }
  }

  const moving = () => state.tool === 'hand' || spaceHeld
  const showTool = () => {
    catcher.dataset.tool = state.tool
    catcher.toggleAttribute('data-moving', spaceHeld)
  }

  /* ——— The pointer ——— */

  /*
   * A drag that moves the canvas, from wherever it starts. The middle button's is the main process's to hear, which
   * keeps its press from every page in the view, a board's, one inside it or one it went to on the web, and says here
   * how far it has gone (`hold`). The left one's, with the hand or the space bar held, lands on the catcher, which is
   * over the boards then; it is heard before a pin or a control under it, which never hears the press.
   */
  let drag: {
    /* The pointer dragging here; null for the middle button, which the main process follows. */
    readonly pointer: number | null
    readonly x: number
    readonly y: number
    readonly pan: { x: number; y: number }
  } | null = null
  /* A press that moved the canvas clicks nothing as it is let go. */
  let swallow = false
  /* Whether the space bar now held has moved the canvas: its release then presses nothing either. */
  let spaceMoved = false

  const stop = (event: Event) => {
    event.preventDefault()
    event.stopPropagation()
  }

  /** The hand shown wherever the pointer goes while it drags. */
  const grabbing = (on: boolean) => {
    document.documentElement.toggleAttribute('data-panning', on)
    host.toggleAttribute('data-panning', on)
    catcher.toggleAttribute('data-dragging', on)
  }

  const grab = (pointer: number | null, x: number, y: number) => {
    drag = { pointer, x, y, pan }
    grabbing(true)
    redraw()
    showControls()
  }

  const dragTo = (x: number, y: number) => {
    if (drag === null) return
    pan = { x: drag.pan.x + x - drag.x, y: drag.pan.y + y - drag.y }
    fitted = false
    apply()
  }

  const release = () => {
    if (drag === null) return
    drag = null
    grabbing(false)
    redraw()
    changed()
  }

  window.addEventListener(
    'pointerdown',
    (event) => {
      swallow = false
      const pressed = event.target as Element
      const theirs = layer.contains(pressed) || pressed.closest?.('[role="menu"]') != null
      // The space bar held moves from anywhere. The hand alone leaves the controls and a pin to be pressed.
      if (event.button !== 0 || !(spaceHeld || (state.tool === 'hand' && !theirs && pressed !== host))) return
      stop(event)
      swallow = true
      spaceMoved = spaceHeld
      try {
        document.documentElement.setPointerCapture(event.pointerId)
      } catch {
        // Let go already: the drag ends with the news of it.
      }
      grab(event.pointerId, event.clientX, event.clientY)
    },
    true,
  )
  window.addEventListener(
    'pointermove',
    (event) => {
      if (drag === null || event.pointerId !== drag.pointer) return
      // Let go where it wasn't heard.
      if (event.buttons === 0) return release()
      stop(event)
      dragTo(event.clientX, event.clientY)
    },
    true,
  )
  for (const kind of ['pointerup', 'pointercancel'] as const)
    window.addEventListener(
      kind,
      (event) => {
        if (drag === null || event.pointerId !== drag.pointer) return
        stop(event)
        release()
        // The clicks a release makes come before this; a later one, from the keyboard, is the person's.
        setTimeout(() => (swallow = false))
      },
      true,
    )
  // Nothing of the press that moved the canvas reaches what it was on.
  for (const kind of ['mousedown', 'mouseup', 'click', 'dblclick', 'dragstart'] as const)
    window.addEventListener(
      kind,
      (event) => {
        if (swallow) stop(event)
      },
      true,
    )

  /** The board under a point of the view, its name over it included, and its button's place, where it shows. */
  const boardUnder = (x: number, y: number): GroundAt | null => {
    const near = BUTTON_GAP + 2
    if (button !== null && x >= button.x - near && x < button.x + BUTTON + near && y >= button.y - near && y < button.y + BUTTON + near)
      return hovered
    const wx = (x - pan.x) / state.zoom
    const wy = (y - pan.y) / state.zoom
    const above = (NAME_ROOM + BUTTON_GAP) / state.zoom
    const one = placed.find((p) => wx >= p.x && wx < p.x + p.def.width && wy >= p.y - above && wy < p.y + p.def.height)
    return one === undefined ? null : { page: one.page, board: one.board }
  }
  const same = (a: GroundAt | null, b: GroundAt | null) => a === b || (a !== null && b !== null && a.page === b.page && a.board === b.board)
  const hover = (next: GroundAt | null) => {
    if (same(next, hovered)) return
    hovered = next
    showControls()
  }
  // Heard wherever the pointer is over the ground; over the controls or a menu of theirs, the board stays as it was, so the
  // button stays as the pointer goes to it.
  window.addEventListener(
    'pointermove',
    (event) => {
      if (event.buttons !== 0 || drag !== null) return
      const over = event.target as Element
      if (layer.contains(over) || over.closest?.('[role="menu"]') != null) return
      hover(boardUnder(event.clientX, event.clientY))
    },
    true,
  )
  document.documentElement.addEventListener('pointerleave', () => hover(null))

  /** A board's own page hears the space bar where the keyboard is in it and not in a field of it. */
  const listenIn = (frame: HTMLIFrameElement) => {
    let inside: Window | null = null
    try {
      inside = frame.contentDocument === null ? null : frame.contentWindow
    } catch {
      // A board that went to another origin keeps its keys to itself.
    }
    if (inside === null) return
    inside.addEventListener(
      'keydown',
      (event) => {
        if (event.key !== ' ' || event.metaKey || event.ctrlKey || event.altKey) return
        if ((event.target as Element).closest?.(SPACE_IS_THEIRS) != null) return
        event.preventDefault()
        holdSpace(true)
      },
      true,
    )
    inside.addEventListener('keyup', (event) => event.key === ' ' && holdSpace(false), true)
    inside.addEventListener('blur', () => holdSpace(false))
    // Using the boards, the pointer over one is its page's to hear, not the ground's: the board it moves in is the one
    // under it. Only heard, never kept from the board.
    inside.addEventListener(
      'pointermove',
      (event) => {
        if (event.buttons !== 0 || drag !== null) return
        const one = placed.find((p) => p.frame === frame)
        hover(one === undefined ? null : { page: one.page, board: one.board })
      },
      { capture: true, passive: true },
    )
  }

  const holdSpace = (held: boolean) => {
    if (spaceHeld === held) return
    spaceHeld = held
    showTool()
    redraw()
  }

  catcher.addEventListener('pointermove', (event) => {
    if (state.tool !== 'point' || moving()) return
    under = at(event.clientX, event.clientY)
    outlined = under
    redraw()
  })
  catcher.addEventListener('pointerleave', () => {
    if (taken !== null) return
    under = null
    outlined = null
    redraw()
  })
  catcher.addEventListener('pointerdown', (event) => {
    event.preventDefault()
    event.stopPropagation()
    if (event.button !== 0) return
    // A page's name opens that page; a board's name, that board on its own.
    const label = document
      .elementsFromPoint(event.clientX, event.clientY)
      .find((element) => element.closest('.althar-name, .althar-row-name'))
    const row = label?.closest<HTMLElement>('.althar-row-name')
    if (row !== null && row !== undefined) return void set({ page: Number(row.dataset.page), view: 'every' })
    const board = label?.closest('.althar-board')
    const named = placed.find((one) => one.node === board)
    if (named !== undefined) return void set({ board: { page: named.page, board: named.board }, view: 'one' })
    if (state.tool !== 'point') return
    const part = outlined ?? at(event.clientX, event.clientY)
    if (part === null) {
      taken = null
      redraw()
      return
    }
    state = { ...state, board: { page: part.placed.page, board: part.placed.board } }
    picked = true
    chosen()
    taken = part
    redraw()
    tell({ kind: 'pointed', ...partOf(part) })
  })
  for (const kind of ['click', 'mousedown', 'mouseup', 'dblclick', 'auxclick', 'contextmenu'])
    catcher.addEventListener(kind, (event) => {
      event.preventDefault()
      event.stopPropagation()
    })

  // Scrolling moves the canvas; pinching, or scrolling with Control or Command held, zooms it about the pointer.
  document.addEventListener(
    'wheel',
    (event) => {
      event.preventDefault()
      if (event.ctrlKey || event.metaKey) {
        const scale = event.deltaMode === 1 ? 0.05 : 0.01
        zoomTo(state.zoom * Math.exp(-event.deltaY * scale), { x: event.clientX, y: event.clientY })
        return
      }
      const step = event.deltaMode === 1 ? 16 : 1
      pan = {
        x: pan.x - (event.shiftKey && event.deltaX === 0 ? event.deltaY : event.deltaX) * step,
        y: pan.y - (event.shiftKey && event.deltaX === 0 ? 0 : event.deltaY) * step,
      }
      fitted = false
      apply()
    },
    { passive: false },
  )

  document.addEventListener('keydown', (event) => {
    if (event.metaKey || event.ctrlKey || event.altKey || controls.owns(event)) return
    const key = event.key
    if (key === ' ') {
      event.preventDefault()
      return holdSpace(true)
    }
    if (key === 'Escape') {
      if (taken !== null) taken = null
      redraw()
      return tell({ kind: 'key', key: 'escape' })
    }
    if (key === '[') return tell({ kind: 'key', key: 'older' })
    if (key === ']') return tell({ kind: 'key', key: 'newer' })
    const lower = key.toLowerCase()
    if (lower === 'v') return void set({ tool: 'point' })
    if (lower === 'h') return void set({ tool: 'hand' })
    if (lower === 'u') return void set({ tool: 'use' })
    if (key === '!' || (key === '1' && event.shiftKey)) return void set({ zoom: 'fit' })
    if (key === ')' || (key === '0' && event.shiftKey)) return void set({ zoom: 1 })
    if (key === '=' || key === '+') return void set({ zoom: 'in' })
    if (key === '-' || key === '_') return void set({ zoom: 'out' })
    if (key === 'ArrowRight' || key === 'ArrowDown') {
      event.preventDefault()
      return void set({ step: 1 })
    }
    if (key === 'ArrowLeft' || key === 'ArrowUp') {
      event.preventDefault()
      return void set({ step: -1 })
    }
  })
  // The space bar on a control or in a menu stays theirs to be pressed with, and is held all the same, so a drag that
  // starts while it is down moves around. Heard before them: once it has moved the canvas, they hear no more of it.
  window.addEventListener(
    'keydown',
    (event) => {
      if (event.key !== ' ' || event.metaKey || event.ctrlKey || event.altKey) return
      if (!event.repeat) spaceMoved = false
      else if (spaceMoved) return stop(event)
      if (controls.owns(event)) holdSpace(true)
    },
    true,
  )
  window.addEventListener(
    'keyup',
    (event) => {
      if (event.key !== ' ') return
      holdSpace(false)
      if (spaceMoved) stop(event)
      spaceMoved = false
    },
    true,
  )
  // The keyboard gone elsewhere takes the space bar's release with it.
  window.addEventListener('blur', () => holdSpace(false))
  // A view that grows or shrinks lays its boards out again for its new shape, where they were fitted to it.
  window.addEventListener('resize', () => {
    if (!fitted) return redraw()
    taken = null
    outlined = null
    layout()
    fit()
  })

  /* ——— What the main process asks, and the controls over the boards ——— */

  const set = (change: GroundChange): GroundNews => {
    mounted()
    if (change.chip !== undefined) chip = change.chip
    let relayout = false
    let refit = false
    if (change.tool !== undefined && change.tool !== state.tool) {
      state = { ...state, tool: change.tool }
      under = null
      outlined = null
      showTool()
      redraw()
    }
    if (change.board !== undefined && exists(change.board)) {
      state = { ...state, board: change.board }
      picked = true
      if (state.view === 'one') relayout = refit = true
      else if (state.page !== -1 && state.page !== change.board.page) state = { ...state, page: change.board.page }
      chosen()
    }
    if (change.page !== undefined && (change.page === -1 || pages[change.page] !== undefined) && change.page !== state.page) {
      state = { ...state, page: change.page }
      if (change.page !== -1 && state.board.page !== change.page) state = { ...state, board: { page: change.page, board: 0 } }
      relayout = refit = state.view === 'every' || change.view === 'every'
    }
    if (change.view !== undefined && change.view !== state.view) {
      state = { ...state, view: change.view }
      relayout = refit = true
    }
    if (change.step !== undefined) {
      const list = all()
      const here = list.findIndex((one) => one.page === state.board.page && one.board === state.board.board)
      const next = list[clamp(here + change.step, 0, list.length - 1)]
      if (next !== undefined && (next.page !== state.board.page || next.board !== state.board.board)) {
        picked = true
        state = { ...state, board: { page: next.page, board: next.board }, ...(state.page !== -1 ? { page: next.page } : {}) }
        relayout = state.view === 'one' || state.page !== -1
        refit = state.view === 'one'
        chosen()
      }
    }
    if (relayout) {
      taken = null
      outlined = null
      under = null
      layout()
    }
    if (change.zoom === 'fit' || refit) fit()
    else if (change.zoom === 'in') zoomTo(ZOOMS.find((one) => one > state.zoom + 0.001) ?? MAX_ZOOM)
    else if (change.zoom === 'out') zoomTo(ZOOMS.findLast((one) => one < state.zoom - 0.001) ?? MIN_ZOOM)
    else if (typeof change.zoom === 'number') zoomTo(change.zoom)
    // In every board, the board chosen by a step is brought into view.
    if (change.step !== undefined && state.view === 'every') {
      const one = placed.find((p) => p.page === state.board.page && p.board === state.board.board)
      if (one !== undefined) {
        const box = boxOf({ placed: one, element: one.frame })
        if (box.x < 0 || box.x + box.width > window.innerWidth || box.y < 0 || box.y + box.height > window.innerHeight) {
          pan = { x: pan.x + window.innerWidth / 2 - (box.x + box.width / 2), y: pan.y + window.innerHeight / 2 - (box.y + box.height / 2) }
          fitted = false
          apply()
        }
      }
    }
    changed()
    return news()
  }
  const controls = controlsIn(layer, (change) => void set(change))

  const download = (at: GroundAt, chosen: BoardFormat, scale: number) => {
    failure = null
    menuOn = null
    fetching = { at, format: chosen, scale }
    tell({ kind: 'download', page: at.page, board: at.board, format: chosen, scale })
  }

  /** A board's box in the view's pixels. */
  const shownBox = (one: Placed) => ({
    x: pan.x + one.x * state.zoom,
    y: pan.y + one.y * state.zoom,
    width: one.def.width * state.zoom,
    height: one.def.height * state.zoom,
  })

  /**
   * Where a board's download button goes: over its top right, at the end of its name; where there's no room there, as
   * at the top of the view, beside its top right, or its top left. Never on a board, so a press on a board is always the
   * board's; with nowhere clear in view, it waits for the board to be moved into room.
   */
  const buttonSpot = (one: Placed): { readonly x: number; readonly y: number } | null => {
    const box = shownBox(one)
    const boards = placed.map(shownBox)
    const clear = (x: number, y: number) =>
      x >= 4 &&
      y >= 4 &&
      x + BUTTON <= window.innerWidth - 4 &&
      y + BUTTON <= window.innerHeight - 4 &&
      boards.every((b) => x + BUTTON <= b.x || x >= b.x + b.width || y + BUTTON <= b.y || y >= b.y + b.height)
    const top = Math.max(4, box.y)
    const spots = [
      { x: clamp(box.x + box.width - BUTTON, 4, window.innerWidth - BUTTON - 4), y: box.y - BUTTON - BUTTON_GAP },
      { x: box.x + box.width + BUTTON_GAP, y: top },
      { x: box.x - BUTTON - BUTTON_GAP, y: top },
    ]
    return spots.find((spot) => clear(spot.x, spot.y)) ?? null
  }

  /** The download button on its board, where one shows: over the board's top right, at the end of its name. */
  const downloadButton = () => {
    button = null
    const at = fetching?.at ?? failure?.at ?? menuOn ?? (drag === null && !spaceHeld ? hovered : null)
    const one = at === null ? undefined : placed.find((p) => p.page === at.page && p.board === at.board)
    if (at === null || one === undefined) return null
    const spot = buttonSpot(one)
    if (spot === null) return null
    button = spot
    const formats = boardFormats(one.def.file)
    return {
      board: one.def.name,
      formats,
      format: formats.includes(format) ? format : 'png',
      onFormat: (chosen: BoardFormat) => {
        format = chosen
        showControls()
      },
      sizes: BOARD_SCALES.map((scale) => ({ scale, ...pixelsOf(one.def, scale), disabled: !drawsAt(one.def, scale) })),
      width: one.def.width,
      height: one.def.height,
      onDownload: (chosen: BoardFormat, scale: number) => download(at, chosen, scale),
      busy: fetching !== null && same(fetching.at, at),
      failed: failure !== null && same(failure.at, at) ? failure.why : null,
      onRetry: () => {
        if (failure !== null) download(failure.at, failure.format, failure.scale)
      },
      onDismiss: () => {
        failure = null
        showControls()
      },
      open: same(menuOn, at),
      onOpenChange: (open: boolean) => {
        menuOn = open ? at : null
        showControls()
      },
      style: { left: `${spot.x}px`, top: `${spot.y}px` },
    }
  }

  showControls = () =>
    controls.show(
      pages,
      state,
      chip === null
        ? null
        : {
            title: chip.title,
            onOpen: () => tell({ kind: 'key', key: 'open' }),
            onClose: () => tell({ kind: 'key', key: 'close' }),
            ...(chip.comment ? { onComment: () => tell({ kind: 'key', key: 'comment' }) } : {}),
          },
      downloadButton(),
    )

  return {
    start: (given, asked) => {
      mounted()
      pages = given
      const board = asked.board !== undefined && exists(asked.board) ? asked.board : { page: 0, board: 0 }
      const page = asked.page !== undefined && (asked.page === -1 || pages[asked.page] !== undefined) ? asked.page : board.page
      state = { view: asked.view ?? 'every', page, board, zoom: 1, tool: asked.tool ?? 'point' }
      showTool()
      layout()
      fit()
      changed()
      return news()
    },
    set,
    next: (after) =>
      new Promise<GroundNews>((done) => {
        const answer = () => {
          clearTimeout(quiet)
          done({ seq, state, events: events.filter((one) => one.seq > after).map((one) => one.event) })
        }
        const quiet = setTimeout(() => {
          waiting = waiting.filter((one) => one !== answer)
          answer()
        }, QUIET_MS)
        if (seq > after) answer()
        else waiting.push(answer)
      }),
    pins: (list) => {
      mounted()
      for (const pin of pins) pin.node.remove()
      pins = list.map((pin) => {
        const node = document.createElement('div')
        node.className = `pin${pin.answered ? ' answered' : ''}${pin.draft ? ' draft' : ''}`
        node.textContent = String(pin.n)
        node.hidden = true
        node.addEventListener('pointerdown', (event) => {
          event.preventDefault()
          event.stopPropagation()
          tell({ kind: 'pin', n: pin.n })
        })
        pinLayer.append(node)
        return { ...pin, node }
      })
      redraw()
      return list
        .filter((pin) => {
          const one = placed.find((p) => pages[p.page]?.name === pin.page && p.def.name === pin.board)
          return one !== undefined && elementIn(one, pin.selector) !== null
        })
        .map((pin) => pin.n)
    },
    find: (page, board, selector) => {
      const p = pages.findIndex((one) => one.name === page)
      const b = pages[p]?.boards.findIndex((one) => one.name === board) ?? -1
      if (p === -1 || b === -1) return null
      let one = placed.find((x) => x.page === p && x.board === b)
      if (one === undefined) {
        set({ board: { page: p, board: b }, ...(state.page !== -1 ? { page: p } : {}) })
        one = placed.find((x) => x.page === p && x.board === b)
      }
      if (one === undefined) return null
      const element = elementIn(one, selector)
      if (element === null) return null
      taken = { placed: one, element }
      const box = boxOf(taken)
      if (box.x < 0 || box.x + box.width > window.innerWidth || box.y < 0 || box.y + box.height > window.innerHeight) {
        pan = { x: pan.x + window.innerWidth / 2 - (box.x + box.width / 2), y: pan.y + window.innerHeight / 2 - (box.y + box.height / 2) }
        fitted = false
        apply()
        changed()
      }
      redraw()
      return partOf(taken)
    },
    clear: () => {
      taken = null
      outlined = null
      under = null
      redraw()
    },
    hold: (by) => {
      if (by === null) return release()
      mounted()
      if (drag === null) grab(null, 0, 0)
      dragTo(by.x, by.y)
    },
    downloaded: (at, why) => {
      if (fetching === null || !same(fetching.at, at)) return
      failure = why === null ? null : { ...fetching, why }
      fetching = null
      showControls()
    },
  }
}

declare global {
  // The ground's handle, in its isolated world's own global: the page's world and the boards' never see it.
  var __altharGround: Ground | undefined
}

/* Made once a world: the first run installs it, and a later run in the same world finds it there. */
globalThis.__altharGround ??= install()
