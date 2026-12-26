import type { AriaAttribute, Role, RoleOptions, TextOptions } from './app'

/*
 * What the native app's window shows, as its driver's `tree` says it (apps/native/crates/app/src/hooks.rs), and a
 * locator's parts found in it as Playwright finds them in a page: by role and accessible name, or by text, inside the
 * parts the locator is scoped to.
 *
 * A part's role is AccessKit's, named as gpui-kit names it (`checkbox`, `textinput`); its name is its label, or else
 * the text painted inside it. A part is inside another where its path in the window's elements starts with the
 * other's, as an element is inside another in the DOM; a line of text carries no path, and is inside a part where it
 * was painted in the part's box, or as the part was. Where Playwright counts a part scrolled out of view as visible,
 * the native window counts only what shows inside its clip, so `toBeVisible` asks more of it.
 */

export interface Box {
  readonly x: number
  readonly y: number
  readonly width: number
  readonly height: number
}

export interface Element {
  readonly path: ReadonlyArray<string>
  readonly role: string | null
  readonly label: string | null
  readonly value: string | null
  readonly description: string | null
  readonly placeholder: string | null
  readonly bounds: Box
  readonly visible: boolean
  /** Under a modal dialog: a browser hides it from what finds parts by their role. */
  readonly under?: boolean
  /** The first line painted since it began: those before it are of what it is over, as a dialog is over a page. */
  readonly from?: number
  /** One past the last line painted in it: each from `from` up to it is its own, scrolled out of it or not. */
  readonly to?: number
  /** What it is seen through: the window, or the list that scrolls it. */
  readonly clip?: Box
  readonly checked?: boolean
  readonly selected?: boolean
  readonly expanded?: boolean
  readonly disabled?: boolean
  /** A field that can be read and not written in. */
  readonly readOnly?: boolean
  readonly focused?: boolean
  /** A heading's level, where it says one. */
  readonly level?: number
  /** A value that is a number: a slider's, a splitter's. */
  readonly number?: number
  /** The attributes of the web element a kit part stands for (`aria-pressed`, `aria-current`). */
  readonly attrs?: Readonly<Record<string, string>>
  /** A picture drawn: where it is read from, and how wide it is in itself. */
  readonly picture?: { readonly address: string; readonly width: number }
}

export interface Line {
  readonly text: string
  /** Its place in the order they were painted. */
  readonly at?: number
  /** All it says, where it is drawn cut short with an ellipsis; null where it is drawn whole. */
  readonly whole?: string | null
  readonly bounds: Box
  /** What it is seen through, as an element's. */
  readonly clip?: Box
  readonly visible: boolean
  /** Its words between what is set among them (a picker, a chip), each run where it stands; none in a line of words alone. */
  readonly runs?: ReadonlyArray<{ readonly text: string; readonly bounds: Box }>
  /** The words of each span in it (inline code, a link), the outer before the inner. */
  readonly spans?: ReadonlyArray<{ readonly text: string; readonly bounds: Box }>
}

/** An element of the kit's own, as the page's: what it is marked by, or the picture it draws, where it has no role. */
export interface Mark {
  readonly tag: string
  readonly attrs: Readonly<Record<string, string>>
  readonly bounds: Box
  readonly visible: boolean
  readonly from: number
}

/** What a marked element says of itself besides: nothing. Its path is no element's, so what is in it is told by where it is. */
const UNSAID = { path: [], role: null, label: null, value: null, description: null, placeholder: null }

export interface Tree {
  /** Its marked elements; none said where a tree is written by hand. */
  readonly marks?: ReadonlyArray<Mark>
  readonly width: number
  readonly height: number
  readonly scale: number
  readonly appearance: 'light' | 'dark'
  readonly reducedMotion: boolean
  /** Whether it is the window in front, whose focus is heard; not said by every test's own. */
  readonly active?: boolean
  readonly elements: ReadonlyArray<Element>
  readonly texts: ReadonlyArray<Line>
}

export type Found = { readonly element: Element } | { readonly line: Line }

/** One step of a locator, each taken on what the steps before it found. */
export type Step =
  | { readonly by: 'role'; readonly role: Role; readonly options: RoleOptions }
  | { readonly by: 'text'; readonly text: string | RegExp; readonly options: TextOptions }
  | { readonly by: 'label'; readonly text: string | RegExp; readonly options: TextOptions }
  | { readonly by: 'placeholder'; readonly text: string | RegExp; readonly options: TextOptions }
  | { readonly by: 'marked'; readonly name: string; readonly value: string | undefined }
  | { readonly by: 'inked' }
  | { readonly by: 'first' }
  | { readonly by: 'last' }
  | { readonly by: 'nth'; readonly index: number }
  | { readonly by: 'filter'; readonly hasText?: string | RegExp; readonly has?: ReadonlyArray<Step>; readonly visible?: boolean }
  | { readonly by: 'or'; readonly other: ReadonlyArray<Step> }

/** ARIA's roles by AccessKit's, where the names differ: the rest are the same name. */
const ROLES: Partial<Record<Role, ReadonlyArray<string>>> = {
  textbox: ['textinput', 'multilinetextinput', 'passwordinput'],
  searchbox: ['searchinput'],
  radio: ['radiobutton'],
  img: ['image'],
  option: ['listboxoption', 'menulistoption'],
  separator: ['splitter'],
  combobox: ['combobox', 'editablecombobox'],
  link: ['link'],
}

const rolesOf = (role: Role): ReadonlyArray<string> => ROLES[role] ?? [role.replace(/[-_ ]/g, '').toLowerCase()]

const normal = (text: string) => text.replace(/\s+/g, ' ').trim()

/** Whether `said` matches as Playwright matches a name or text: whole and in its case when exact, else within it in any case. */
export const matches = (said: string, wanted: string | RegExp, exact = false): boolean => {
  if (wanted instanceof RegExp) return wanted.test(said)
  const one = normal(said)
  const other = normal(wanted)
  return exact ? one === other : one.toLowerCase().includes(other.toLowerCase())
}

const centre = (box: Box) => ({ x: box.x + box.width / 2, y: box.y + box.height / 2 })

const holds = (box: Box, point: { readonly x: number; readonly y: number }) =>
  point.x >= box.x && point.x < box.x + box.width && point.y >= box.y && point.y < box.y + box.height

/** A line as what is painted where: whole, or run by run where a picker or a chip is set among its words. */
const runsOf = (line: Line): ReadonlyArray<Line> =>
  line.runs === undefined || line.runs.length === 0 ? [line] : line.runs.map((run) => ({ ...run, at: line.at, visible: line.visible }))

/** What a line says on the page: whole, where it is drawn cut. */
const saidIn = (line: Line) => line.whole ?? line.text

/** Whether a line is painted inside a part: over it, not under it, as a page's is under a dialog. */
const paintedIn = (element: Element, line: Line) =>
  (line.at ?? Infinity) >= (element.from ?? 0) && holds(element.bounds, centre(line.bounds))

/** Whether a line was painted as a part was: its own, wherever it is scrolled to. */
const paintedAs = ({ from, to }: Element, { at }: Line) =>
  at !== undefined && from !== undefined && to !== undefined && at >= from && at < to

/** How far out of its part a line kept for a screen reader starts: its margin, as `VisuallyHidden` has it. */
const UNSEEN = 2

/** Whether a line starts in a part: words no one sees run on out of it from there, their middle anywhere. */
const startsIn = (box: Box, line: Box) =>
  holds({ x: box.x - UNSEEN, y: box.y - UNSEEN, width: box.width + UNSEEN * 2, height: box.height + UNSEEN * 2 }, line)

/** Whether a line is a part's to be read: over it, or kept in it for a screen reader. */
const readIn = (element: Element, line: Line) => paintedIn(element, line) || (!line.visible && startsIn(element.bounds, line.bounds))

/** The lines of text painted inside a part. */
const linesIn = (tree: Tree, element: Element) => tree.texts.flatMap(runsOf).filter((line) => readIn(element, line))

/** Whether a line of a part is scrolled or cut out of its sight, which the web's text content has too. */
const outOfSight = ({ bounds }: Element, line: Line) => !line.visible || !holds(bounds, centre(line.bounds))

/** Whether two lines stand on one row. */
const onOneRow = (one: Box, other: Box) => Math.abs(centre(one).y - centre(other).y) < Math.min(one.height, other.height) / 2

/**
 * Lines in the order they are read. The window paints a sentence's own words before what is set among them (a picker, a
 * link), so words and links that run on along each row are put where they stand; anything set in columns stays as it was
 * painted, which is its order in the window.
 */
export const inReadingOrder = (lines: ReadonlyArray<Line>): ReadonlyArray<Line> => {
  const rows: Array<Array<Line>> = []
  for (const line of lines) {
    const row = rows.find(([first]) => first !== undefined && onOneRow(first.bounds, line.bounds))
    if (row === undefined) rows.push([line])
    else row.push(line)
  }
  for (const row of rows) row.sort((one, other) => one.bounds.x - other.bounds.x)
  const runsOn = rows.every((row) =>
    row.every((line, at) => {
      const before = row[at - 1]
      return before === undefined || line.bounds.x - (before.bounds.x + before.bounds.width) < line.bounds.height * 1.5
    }),
  )
  if (!runsOn) return lines
  return rows.toSorted(([one], [other]) => (one === undefined || other === undefined ? 0 : one.bounds.y - other.bounds.y)).flat()
}

/** What a part or a line says: its text, lines joined by a space. */
export const textOf = (tree: Tree, found: Found): string =>
  'line' in found ? saidIn(found.line) : inReadingOrder(linesIn(tree, found.element)).map(saidIn).join(' ')

/**
 * All the lines in a part: as they are read, or, where some are scrolled out of sight, as they were painted, since what is
 * scrolled away lies on the rows of what is over it.
 */
const allIn = (tree: Tree, element: Element): ReadonlyArray<Line> => {
  const lines = tree.texts.flatMap(runsOf).filter((line) => readIn(element, line) || paintedAs(element, line))
  if (!lines.some((line) => outOfSight(element, line))) return inReadingOrder(lines)
  return lines.toSorted((one, other) => (one.at ?? 0) - (other.at ?? 0))
}

/**
 * What a part holds, as Playwright reads the web's text content: what is drawn in it, and a menu item's description where the
 * menu says it at its foot, which the web keeps in the item, unseen (`Menu`'s `descriptions="foot"`).
 */
export const contentOf = (tree: Tree, found: Found): string => {
  const lines = 'line' in found ? [found.line] : allIn(tree, found.element)
  const drawn = lines.map(saidIn).join(' ')
  if (!('element' in found) || !/menu.?item/i.test(found.element.role ?? '')) return drawn
  const { description } = found.element
  return description === null || normal(drawn).includes(normal(description)) ? drawn : `${drawn} ${description}`
}

/** Roles ARIA never names by what is inside them: without a label they have no name, as Playwright reads the web's. */
const UNNAMED: ReadonlySet<string> = new Set([
  'alertdialog',
  'article',
  'banner',
  'complementary',
  'contentinfo',
  'dialog',
  'figure',
  'form',
  'group',
  'list',
  'listitem',
  'main',
  'menu',
  'navigation',
  'radiogroup',
  'region',
  'search',
])

/** A part's accessible name: its label, or the text inside it, where its role is named by that. */
export const nameOf = (tree: Tree, element: Element) =>
  normal(element.label ?? (element.role !== null && UNNAMED.has(element.role) ? '' : textOf(tree, { element })))

export const boundsOf = (found: Found): Box => ('line' in found ? found.line.bounds : found.element.bounds)

export const visibleOf = (found: Found): boolean => ('line' in found ? found.line.visible : found.element.visible)

/** Whether a part is laid out past the top or the bottom of what it is seen through, to be scrolled to: visible, as Playwright has it. */
export const scrolledOut = (now: Tree, found: Found): boolean => {
  const { clip } = 'element' in found ? found.element : found.line
  const box = boundsOf(found)
  // What clips it is empty where a card's own corners, scrolled away with it, clip it too: it starts where that ends.
  const past = (view: Pick<Box, 'y' | 'height'>) => box.y >= view.y + view.height || box.y + box.height <= view.y
  return (past({ y: 0, height: now.height }) || (clip !== undefined && past(clip))) && box.width > 0 && box.height > 0
}

/** What Playwright's `getAttribute` reads of a part, for the ARIA states the tree has. */
export const attributeOf = (found: Found, name: AriaAttribute): string | null => {
  if ('line' in found) return null
  const { element } = found
  // The label is the tree's: the web's `aria-labelledby` names another part, which has none here.
  const said = element.attrs?.[name]
  if (said !== undefined && name !== 'aria-label') return said
  const state = (value: boolean | undefined) => (value === undefined ? null : String(value))
  if (name === 'aria-checked') return state(element.checked)
  if (name === 'aria-selected') return state(element.selected)
  if (name === 'aria-expanded') return state(element.expanded)
  if (name === 'aria-disabled') return state(element.disabled)
  if (name === 'aria-label') return element.label
  if (name === 'aria-description') return element.description
  if (name === 'aria-valuenow') return element.number === undefined ? element.value : String(element.number)
  if (name === 'aria-valuetext') return element.value
  return null
}

/** What a reading comes to where the part doesn't say it at all: whether a field has the keys, or a part is checked. */
export const UNSAID_NOW = '(it doesn’t say)'

/**
 * Whether what was read shows that a part isn't as `wanted`, for an assertion with `not`. Of a part that isn't there, of several,
 * or of one that doesn't say, it shows nothing, and is waited on: an assertion that passed on those would pass whatever the app did.
 */
export const isNot = (says: string, wanted: string | RegExp): boolean =>
  !/^(\(\d+ parts\)|\d+ parts)$/.test(says) && says !== UNSAID_NOW && !(wanted instanceof RegExp ? wanted.test(says) : says === wanted)

/** Whether `inner` is inside `outer`: `undefined` is the whole window. */
const inside = (tree: Tree, outer: Found | undefined, inner: Found): boolean => {
  if (outer === undefined) return true
  if ('line' in outer) return false
  const { element } = outer
  if (!('line' in inner)) return under(element, inner.element)
  const { line } = inner
  if (paintedIn(element, line) || paintedAs(element, line)) return true
  // Scrolled out of it, a line stands past its box: it is still inside where a part of it that scrolled out holds it.
  return !line.visible && tree.elements.some((part) => !part.visible && under(element, part) && paintedIn(part, line))
}

/** Whether a part is under another in the window's elements; one of the two marked rather than an element, by where it is. */
const under = (outer: Element, part: Element) =>
  outer.path.length === 0 || part.path.length === 0
    ? outer !== part && holds(outer.bounds, centre(part.bounds))
    : part.path.length > outer.path.length && outer.path.every((id, index) => part.path[index] === id)

/** In the window's order: top to bottom, then left to right, each once. */
const ordered = (found: ReadonlyArray<Found>): Array<Found> => {
  const once = [...new Set(found.map((one) => ('line' in one ? one.line : one.element)))]
  const all = once.map((one): Found => ('path' in one ? { element: one } : { line: one }))
  return all.sort((a, b) => boundsOf(a).y - boundsOf(b).y || boundsOf(a).x - boundsOf(b).x)
}

const byRole = (tree: Tree, role: Role, options: RoleOptions) => {
  const roles = rolesOf(role)
  return tree.elements.filter(
    (element) =>
      element.role !== null &&
      element.under !== true &&
      roles.includes(element.role) &&
      (options.name === undefined || matches(nameOf(tree, element), options.name, options.exact)) &&
      (options.level === undefined || element.level === options.level) &&
      (options.checked === undefined || element.checked === options.checked) &&
      (options.selected === undefined || element.selected === options.selected),
  )
}

/** Whether two lines are seen through the same list, so one shows and one doesn't only for where it is scrolled to. */
const seenAlike = ({ clip: a }: Line, { clip: b }: Line) =>
  a !== undefined && b !== undefined && a.height > 0 && a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height

/** Whether `next` goes on from `line` as the next line of one paragraph: straight under it, as tall, over the same width. */
const goesOn = (line: Line, next: Line) => {
  const [a, b] = [line.bounds, next.bounds]
  return (
    Math.abs(a.height - b.height) < 0.5 &&
    Math.abs(b.y - (a.y + a.height)) < 1.5 &&
    b.x < a.x + a.width &&
    a.x < b.x + b.width &&
    (line.visible === next.visible || seenAlike(line, next))
  )
}

/** A line as it is read: with what is set among its words, a picker or a link, which is painted apart from it. */
export const saidOf = (tree: Pick<Tree, 'texts'>, line: Line): string => {
  if (line.runs === undefined || line.runs.length === 0) return line.text
  const among = tree.texts.filter((one) => one !== line && holds(line.bounds, centre(one.bounds)))
  return [...runsOf(line), ...among]
    .toSorted((one, other) => one.bounds.x - other.bounds.x)
    .map((one) => one.text)
    .join(' ')
    .replace(/ (?=[,.;:!?)])/g, '')
}

/** The lines painted, one paragraph's together: a line of text wrapped is painted line by line. */
const paragraphsOf = (texts: ReadonlyArray<Line>): ReadonlyArray<ReadonlyArray<Line>> => {
  const paragraphs: Array<Array<Line>> = []
  for (const line of texts) {
    const last = paragraphs.at(-1)
    const before = last?.at(-1)
    if (last !== undefined && before !== undefined && goesOn(before, line)) last.push(line)
    else paragraphs.push([line])
  }
  return paragraphs
}

/** A paragraph's lines as one: its words, and the box that holds them. */
const joined = (lines: ReadonlyArray<Line>): Line => {
  const boxes = lines.map((line) => line.bounds)
  const [x, y] = [Math.min(...boxes.map((box) => box.x)), Math.min(...boxes.map((box) => box.y))]
  return {
    // A word broken after its own hyphen goes on, on the next line; any other line ends at a space.
    text: lines.reduce((said, line) => (said === '' || /\S-$/.test(said) ? said + line.text.trim() : `${said} ${line.text.trim()}`), ''),
    bounds: {
      x,
      y,
      width: Math.max(...boxes.map((box) => box.x + box.width)) - x,
      height: Math.max(...boxes.map((box) => box.y + box.height)) - y,
    },
    visible: lines.some((line) => line.visible),
    ...(lines[0]?.at === undefined ? {} : { at: lines[0].at }),
    ...(lines[0]?.clip === undefined ? {} : { clip: lines[0].clip }),
  }
}

/** The spans of a line that say what is looked for, an element each on the web: of one inside another, the inner. */
const spansSaying = (line: Line, says: (text: string) => boolean): ReadonlyArray<Line> => {
  const saying = (line.spans ?? []).filter((span) => says(span.text))
  return saying
    .filter((span, at) => !saying.slice(at + 1).some((inner) => holds(span.bounds, centre(inner.bounds))))
    .map(({ text, bounds }) => ({ ...line, text, bounds, whole: null, runs: [], spans: [] }))
}

/** What a step that looks for parts finds in the whole window, wherever it looks from. */
const candidatesOf = (
  tree: Tree,
  step: Extract<Step, { by: 'role' | 'text' | 'label' | 'placeholder' | 'marked' }>,
): ReadonlyArray<Found> => {
  if (step.by === 'role') return byRole(tree, step.role, step.options).map((element) => ({ element }))
  if (step.by === 'text') {
    const wanted = (text: string) => matches(text, step.text, step.options.exact)
    // A line drawn cut short is found by all it says, as the page's text is whole however it is drawn.
    const says = (line: Line) => [line.text, saidIn(line), saidOf(tree, line)].some(wanted)
    // A sentence set over several lines is found whole, where no line of it is what is looked for.
    return paragraphsOf(tree.texts)
      .flatMap((lines) => {
        const said = lines.flatMap((line) => {
          const spans = spansSaying(line, wanted)
          return spans.length > 0 ? spans : says(line) ? [line] : []
        })
        const whole = joined(lines)
        if (said.length > 0) return said
        if (lines.length > 1 && says(whole)) return [whole]
        return []
      })
      .map((line) => ({ line }))
  }
  if (step.by === 'marked')
    return (tree.marks ?? [])
      .filter(({ attrs }) => attrs[step.name] !== undefined && (step.value === undefined || attrs[step.name] === step.value))
      .map((mark) => ({ element: { ...UNSAID, ...mark } }))
  // A field's label is its name; a placeholder is kept apart from it.
  return tree.elements
    .filter((element) => {
      const said = step.by === 'label' ? element.label : element.placeholder
      if (said === null || !matches(said, step.text, step.options.exact)) return false
      // A choice is named by the words in it, which are no label, as Playwright has it.
      return step.by !== 'label' || element.role !== 'radiobutton' || textOf(tree, { element }) !== said
    })
    .map((element) => ({ element }))
}

/** What a locator's steps find in the tree, in the window's order: inside `from`, where a filter's `has` looks. */
export const resolve = (tree: Tree, steps: ReadonlyArray<Step>, from?: Found): Array<Found> => {
  let found: Array<Found | undefined> = [from]
  for (const step of steps) {
    const scopes = found
    if (step.by === 'role' || step.by === 'text' || step.by === 'label' || step.by === 'placeholder' || step.by === 'marked') {
      const candidates = candidatesOf(tree, step)
      found = ordered(candidates.filter((candidate) => scopes.some((scope) => inside(tree, scope, candidate))))
    } else {
      const some = found.filter((one): one is Found => one !== undefined)
      if (step.by === 'inked') found = some.filter((one) => 'element' in one && one.element.attrs?.['data-inked'] !== undefined)
      else if (step.by === 'first') found = some.slice(0, 1)
      else if (step.by === 'last') found = some.slice(-1)
      else if (step.by === 'nth') found = some.slice(step.index, step.index + 1)
      else if (step.by === 'or') found = ordered([...some, ...resolve(tree, step.other)])
      else {
        const { hasText, has, visible } = step
        found = some.filter(
          (one) =>
            (hasText === undefined || matches(textOf(tree, one), hasText)) &&
            (has === undefined || resolve(tree, has, one).length > 0) &&
            (visible === undefined || (visibleOf(one) || scrolledOut(tree, one)) === visible),
        )
      }
    }
  }
  return found.filter((one): one is Found => one !== undefined)
}

/** Playwright's names for keys, as GPUI names them where they differ. */
const KEYS: Record<string, string> = {
  Escape: 'escape',
  Enter: 'enter',
  Tab: 'tab',
  Backspace: 'backspace',
  Delete: 'delete',
  Space: 'space',
  ArrowUp: 'up',
  ArrowDown: 'down',
  ArrowLeft: 'left',
  ArrowRight: 'right',
  Home: 'home',
  End: 'end',
  PageUp: 'pageup',
  PageDown: 'pagedown',
  Comma: ',',
  Period: '.',
  Slash: '/',
  Backslash: '\\',
  Backquote: '`',
  Minus: '-',
  Equal: '=',
  BracketLeft: '[',
  BracketRight: ']',
  Semicolon: ';',
  Quote: "'",
}

const MODIFIERS: Record<string, string> = {
  ControlOrMeta: 'secondary',
  Control: 'ctrl',
  Meta: 'cmd',
  Alt: 'alt',
  Shift: 'shift',
}

/** A chord in Playwright's names (`ControlOrMeta+Shift+Comma`) as gpui-kit's `key` takes it (`secondary-shift-,`). */
export const keystroke = (chord: string): string =>
  chord
    .split('+')
    .map((part) => {
      const named = MODIFIERS[part] ?? KEYS[part] ?? /^Key([A-Z])$/.exec(part)?.[1] ?? /^Digit(\d)$/.exec(part)?.[1]
      return (named ?? part).toLowerCase()
    })
    .join('-')
