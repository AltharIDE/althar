/*
 * The steps of a random walk through the app (wander.ts): what one is, how the next is chosen by a seeded chance from what
 * the window shows, and how a walk that went wrong is cut down to the shortest that still does.
 */

import type { Box, Element, Line, Tree } from '../../../desktop/e2e/driver/nativeTree'

/** One step, said so that it can be taken again, in either app: a part by its role, its name and which of those so named. */
export type Step =
  | { readonly do: 'press'; readonly role: string; readonly name: string; readonly nth: number }
  | { readonly do: 'write'; readonly role: string; readonly name: string; readonly nth: number; readonly words: string }
  | { readonly do: 'key'; readonly chord: string }
  | { readonly do: 'scroll'; readonly x: number; readonly y: number; readonly by: number }
  | { readonly do: 'drag'; readonly from: Spot; readonly to: Spot }
  | { readonly do: 'resize'; readonly width: number; readonly height: number }
  | { readonly do: 'scheme'; readonly scheme: 'light' | 'dark' }

/** A place in the window, as a share of it each way. */
type Spot = readonly [x: number, y: number]

/** A chance that gives the same again from the same seed (mulberry32), from 0 up to 1. */
export const chanceOf = (seed: number) => {
  let now = seed >>> 0
  return () => {
    now = (now + 0x6d2b79f5) >>> 0
    let t = now
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296
  }
}

/** ARIA's names for AccessKit's roles that a person presses, writes in or picks. */
const PRESSED: Readonly<Record<string, string>> = {
  button: 'button',
  link: 'link',
  tab: 'tab',
  checkbox: 'checkbox',
  switch: 'switch',
  radiobutton: 'radio',
  menuitem: 'menuitem',
  menuitemcheckbox: 'menuitemcheckbox',
  menuitemradio: 'menuitemradio',
  listboxoption: 'option',
  treeitem: 'treeitem',
  combobox: 'combobox',
  slider: 'slider',
}
const WRITTEN: Readonly<Record<string, string>> = {
  textinput: 'textbox',
  multilinetextinput: 'textbox',
  passwordinput: 'textbox',
  searchinput: 'searchbox',
  editablecombobox: 'combobox',
}

/**
 * What reaches outside the window, or ends the walk: the app quit, its window closed, the workspace gone, a page opened
 * in the person's browser, a new version put in, a recording made.
 */
const KEPT_OUT = [
  /^(quit|close|minimi[sz]e|maximi[sz]e|restore|full screen)( the)?( window)?$/i,
  /\b(quit|restart|relaunch|update now|forget|sign out|erase|start over)\b/i,
  /\bdelete (the |this )?(workspace|everything|project)\b/i,
  /\b(open|show|reveal|view|see) (it |this |them )?(in|on) (your |the )?(browser|github|finder|files|file manager|editor|terminal)\b/i,
  /\b(report a problem|send report|record)\b/i,
  // A shell of this computer's, which would do what is written.
  /^terminal input$/i,
  // The speech model, some 670 MB of it.
  /^download( .*)?$/i,
]

/** What is written in fields: long, right to left, of several scripts, of several lines, and what a form takes for its own. */
export const WORDS = [
  'a',
  'Round refunds to the cent',
  'n'.repeat(400),
  `${'a sentence that goes on '.repeat(30)}and ends`,
  'مرحبا بالعالم، هذا نص من اليمين إلى اليسار 123 abc',
  'שלום עולם (English) סוף',
  '👩‍👩‍👧‍👦🏳️‍🌈 e\u0301 👍🏽 🇪🇺',
  '漢字とかな交じり文、句読点。',
  'one\ntwo\n\nfour',
  '\ttabbed  and   spaced ',
  '# Heading\n\n- **bold** `code` [link](https://example.com)\n\n```ts\nconst a = 1\n```',
  '/',
  '@',
  '"\\\'<b>&amp;${x}%s',
  '-1',
  '99999999999999999999',
]

const MOVES = ['Tab', 'Shift+Tab', 'Escape', 'Enter', 'Space', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End']
const EDITS = [
  'PageUp',
  'PageDown',
  'Backspace',
  'Delete',
  'Shift+ArrowLeft',
  'Shift+Home',
  'Alt+ArrowLeft',
  'Alt+ArrowRight',
  'Shift+Enter',
]
/** Every shortcut the app has or may take, but those that quit it, close its window or hide it. */
const SHORTCUTS = [
  ...'abcdefgijklnoprstuvxyz0123456789'.split('').map((key) => `ControlOrMeta+${key}`),
  ...['Comma', 'Period', 'Slash', 'Backslash', 'BracketLeft', 'BracketRight', 'Minus', 'Equal', 'Enter', 'Backquote'].map(
    (key) => `ControlOrMeta+${key}`,
  ),
  ...'abcdefgijklnoprstuvxyz'.split('').map((key) => `ControlOrMeta+Shift+${key}`),
]
const SIZES = [
  [1280, 840],
  [880, 600],
  [900, 640],
  [1440, 900],
  [1000, 700],
] as const

/** A part that can be pressed or written in, as a step names it. */
export interface Part {
  readonly role: string
  readonly name: string
  readonly nth: number
  readonly writes: boolean
  readonly box: Box
}

const within = (part: Box, clip: Box | undefined): Box => {
  if (clip === undefined) return part
  const [x, y] = [Math.max(part.x, clip.x), Math.max(part.y, clip.y)]
  return {
    x,
    y,
    width: Math.min(part.x + part.width, clip.x + clip.width) - x,
    height: Math.min(part.y + part.height, clip.y + clip.height) - y,
  }
}

/** What a person can press or write in, as shown, but what is kept out. */
export const partsOf = (tree: Tree, nameOf: (tree: Tree, element: Element) => string): ReadonlyArray<Part> => {
  const counted = new Map<string, number>()
  return tree.elements.flatMap((element) => {
    const role = element.role ?? ''
    const writes = role in WRITTEN
    const said = WRITTEN[role] ?? PRESSED[role]
    if (said === undefined || !element.visible || element.under === true) return []
    const name = nameOf(tree, element).replace(/\s+/g, ' ').trim()
    const key = `${said} ${name}`
    const nth = counted.get(key) ?? 0
    counted.set(key, nth + 1)
    const box = within(within(element.bounds, element.clip), { x: 0, y: 0, width: tree.width, height: tree.height })
    if (element.disabled === true || box.width < 2 || box.height < 2) return []
    if (KEPT_OUT.some((one) => one.test(name))) return []
    return [{ role: said, name, nth, writes, box }]
  })
}

/** The next step, by chance, from what is shown. */
export const chosen = (parts: ReadonlyArray<Part>, chance: () => number): Step => {
  const of = <T>(some: ReadonlyArray<T>): T => some[Math.floor(chance() * some.length)]!
  const at = chance()
  const { role, name, nth, writes } = parts.length === 0 ? { role: '', name: '', nth: 0, writes: false } : of(parts)
  const fields = parts.filter((one) => one.writes)
  if (at < 0.55 && role !== '') return writes ? { do: 'write', role, name, nth, words: of(WORDS) } : { do: 'press', role, name, nth }
  if (at < 0.65 && fields.length > 0) {
    const field = of(fields)
    return { do: 'write', role: field.role, name: field.name, nth: field.nth, words: of(WORDS) }
  }
  if (at < 0.75) return { do: 'key', chord: of(MOVES) }
  if (at < 0.79) return { do: 'key', chord: of(EDITS) }
  if (at < 0.86) return { do: 'key', chord: of(SHORTCUTS) }
  const spot = (): Spot => [Math.round(chance() * 100) / 100, Math.round(chance() * 100) / 100]
  if (at < 0.93) {
    const [x, y] = spot()
    return { do: 'scroll', x, y, by: of([-2000, -300, -40, 40, 300, 2000]) }
  }
  if (at < 0.96) return { do: 'drag', from: spot(), to: spot() }
  if (at < 0.98) {
    const [width, height] = of(SIZES)
    return { do: 'resize', width, height }
  }
  return { do: 'scheme', scheme: of(['light', 'dark'] as const) }
}

/** A step in a line. */
export const saidOf = (step: Step): string => {
  switch (step.do) {
    case 'press':
      return `press ${step.role} ${JSON.stringify(step.name)}${step.nth === 0 ? '' : ` (${step.nth + 1})`}`
    case 'write':
      return `write ${JSON.stringify(step.words.length > 40 ? `${step.words.slice(0, 40)}…` : step.words)} in ${step.role} ${JSON.stringify(step.name)}`
    case 'key':
      return `key ${step.chord}`
    case 'scroll':
      return `scroll ${step.by} at ${step.x}, ${step.y}`
    case 'drag':
      return `drag ${step.from.join(', ')} to ${step.to.join(', ')}`
    case 'resize':
      return `resize ${step.width} × ${step.height}`
    case 'scheme':
      return `scheme ${step.scheme}`
  }
}

/** Layers that open over the window, and go. */
const LAYERS = ['dialog', 'alertdialog', 'menu', 'listbox', 'tooltip']
const box = ({ x, y, width, height }: Box) => `${Math.round(x)}, ${Math.round(y)}, ${Math.round(width)} × ${Math.round(height)}`
const inside = (path: ReadonlyArray<string>, of: ReadonlyArray<string>) =>
  path.length > of.length && of.every((one, at) => path[at] === one)

/** What is wrong with a window as it stands, whatever was done in it: each once, by what it is of. */
export const wrongIn = (tree: Tree): ReadonlyArray<string> => {
  const wrong: Array<string> = []
  const focused = tree.elements.filter((one) => one.focused === true)
  // A part and the one it holds may both say so, as a combobox and its line do.
  const apart = focused.filter((one) => !focused.some((other) => other !== one && inside(other.path, one.path)))
  if (apart.length > 1)
    wrong.push(`${apart.length} parts have the focus: ${apart.map((one) => `${one.role} ${JSON.stringify(one.label)}`).join(', ')}`)
  for (const layer of tree.elements) {
    if (!LAYERS.includes(layer.role ?? '') || !layer.visible) continue
    const holds =
      tree.elements.some((one) => one !== layer && inside(one.path, layer.path)) ||
      tree.texts.some((line) => (line.at ?? 0) >= (layer.from ?? 0) && (line.at ?? 0) < (layer.to ?? Infinity))
    if (!holds) wrong.push(`a ${layer.role} with nothing in it: ${JSON.stringify(layer.label)} at ${box(layer.bounds)}`)
  }
  // A task's graph is moved about under the window, as a map is, and a board's lanes are scrolled across: what is past
  // the edge is come to.
  const moved = tree.elements.some(
    (one) => one.visible && ((one.role === 'button' && one.label === 'Fit') || (one.role === 'region' && one.label === 'Up next')),
  )
  if (moved) return wrong
  for (const line of tree.texts)
    if (outOf(tree, line)) wrong.push(`words past the window’s edge: ${JSON.stringify(line.text.slice(0, 60))} at ${box(line.bounds)}`)
  return wrong
}

/** Whether a line shows, and goes on past the window's side with nothing that cuts it there or scrolls to the rest. */
const outOf = (tree: Tree, line: Line) => {
  if (!line.visible || line.text.trim() === '') return false
  const { x, width } = line.bounds
  const clip = line.clip
  const cut = clip !== undefined && clip.x + clip.width < tree.width - 1 && clip.x > 1
  return !cut && (x + width > tree.width + 2 || x < -2)
}

/**
 * The shortest of `steps` that still goes wrong, by taking stretches out, longest and earliest first, while `fails` says the rest does.
 * It stops as `over` says its time is up, with the shortest until then.
 */
export const shortest = async <T>(
  steps: ReadonlyArray<T>,
  fails: (some: ReadonlyArray<T>) => Promise<boolean>,
  over: () => boolean = () => false,
): Promise<ReadonlyArray<T>> => {
  let kept = steps
  for (let size = Math.ceil(kept.length / 2); size >= 1; size = size === 1 ? 0 : Math.ceil(size / 2)) {
    for (let from = 0; from < kept.length;) {
      if (over()) return kept
      const rest = [...kept.slice(0, from), ...kept.slice(from + size)]
      if (await fails(rest)) kept = rest
      else from += size
    }
  }
  return kept
}

/**
 * Whether what was drawn stale is only of when it was looked at: a clock that turned in between ("1m ago", "for 21s"), or the
 * idea in Home's heading going for the next, a motion the check doesn't hear of.
 */
export const onlyLater = (where: string): boolean => {
  if (where.includes('"Ask Althar to ')) return true
  // Each side's parts and words, a time as any other: which is over which may differ too.
  const [was, whole] = where.split('; whole at ').map((one) => one.replace(/^.*?: /, '').split(' › '))
  const timeless = (one: ReadonlyArray<string> | undefined) =>
    one
      ?.map((part) => part.replace(/just now|\b\d+[smhd]\b( \d+s\b)?( ago)?/g, '…'))
      .toSorted()
      .join(' › ')
  return was?.join(' › ') !== whole?.join(' › ') && timeless(was) === timeless(whole)
}

/** What stands in the window where something was drawn stale, as the app's log says it (settling.rs): as it was, and drawn whole. */
export const whereStale = (said: string, before: Tree, after: Tree): string => {
  const places = [...said.matchAll(/bounds: Bounds \{ origin: Point \{ x: (-?[\d.]+)px \(scaled\), y: (-?[\d.]+)px \(scaled\)/g)]
  // The first of each side is its own box; the rest are what cuts it.
  const [first, last] = [
    places[0],
    said.includes('drawn whole') ? places.find((one) => one.index > said.indexOf('drawn whole')) : undefined,
  ]
  return [
    ['it was', before, first],
    ['whole', after, last],
  ]
    .flatMap(([when, tree, at]) => {
      if (at === undefined) return []
      const { scale, elements, texts } = tree as Tree
      const [x, y] = [Number((at as RegExpExecArray)[1]) / scale + 1, Number((at as RegExpExecArray)[2]) / scale + 1]
      const holds = (one: Box) => x >= one.x && x < one.x + one.width && y >= one.y && y < one.y + one.height
      const around = elements.filter((one) => one.visible && holds(one.bounds)).slice(-3)
      const words = texts.filter((one) => one.visible && holds(one.bounds)).map((one) => JSON.stringify(one.text.slice(0, 60)))
      return [
        `${when as string} at ${Math.round(x)}, ${Math.round(y)}: ${[...around.map((one) => `${one.role} ${JSON.stringify(one.label)}`), ...words].join(' › ')}`,
      ]
    })
    .join('; ')
}
