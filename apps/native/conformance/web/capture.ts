/*
 * The web side of the conformance suite: each story of the React kit's Storybook, in Chromium, in light and dark, at
 * each scale and in each variant asked for, captured as the conformance README says (apps/native/conformance/
 * README.md): the accessibility tree's meaningful nodes with their boxes, the painted lines of text, the frame, and
 * where Tab takes focus. The kit is the oracle; the native gallery writes the same files, and compare/compare.ts holds
 * the one to the other.
 *
 *   bun apps/native/conformance/web/capture.ts [--stories 'primitives-*,foundations-icon--*'] [--themes light,dark]
 *     [--scales 1,2] [--variants none,w360,reduced,w360+reduced] [--viewport 900x900] [--pages 3] [--timeout 20000]
 *     [--no-focus] [--no-motion] [--plays real|testing-library] [--static <dir>] [--build] [--out <dir>]
 *
 * --variants lists the variants to capture each case in, `none` for none (the default): `w<px>` lays the story out
 * that wide, `reduced` with reduced motion, `nohover` as a touch screen (no hover, a coarse pointer), `inactive` as a
 * window behind another, `pseudo` in the pseudo-locale; joined with `+`, several at once.
 *
 * A story that moves (an animation, a transition or a frame loop of its own while it was captured) is opened again
 * on a clock of the capture's (motionInPage.ts), from its first frame through its play to where it settles, and
 * what moved is sampled into motion.json (README, `motion.json`); --no-motion leaves that out.
 *
 * --plays runs each story's play from its script (plays.ts, crates/gallery/data/plays) instead of Storybook's own, its
 * actions made as a person makes them (`real`) or through user-event (`testing-library`); a story whose play has steps
 * the translator couldn't say is played by Storybook as ever. Without it, a play that throws is played again from its
 * script, `real`, and said to have stopped where that stops too (case.json, `play`). On the motion clock the script is run in the page through
 * user-event either way, from the story's first frame, as the play is: a person's input can't be stepped by it.
 *
 * It serves a static build of the Storybook (--static, taken as it is; by default out/storybook here, built when it's
 * missing, when what it is made of has changed since, or with --build) and opens each story in a page of its own, so nothing one story leaves behind reaches the next. A
 * story that throws or doesn't finish in time is an error case, written as error.txt, and the run goes on.
 */

import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { delimiter, join, relative, resolve, sep } from 'node:path'

import type { BrowserContext, BrowserType, CDPSession, Page } from 'playwright'

import {
  type Box,
  type CaseFocus,
  type CaseNode,
  type CaseText,
  caseKey,
  collapseSpace,
  isVariant,
  orderVariants,
  readingOrder,
  relativeTo,
  roundBox,
  union,
} from '../compare/case'
import held from '../held.json'
import { ariaRole, meaningful, ranged, type State, valued } from '../compare/roles'
import {
  blurWindow,
  describeStory,
  type ExtraPiece,
  focusShown,
  loaded,
  loadPictures,
  markForDevTools,
  keepLateModules,
  movedSoFar,
  playThrew,
  readTexts,
  renderPhase,
  settle,
  shownError,
  seedFields,
  watchFrames,
  watchPage,
  windowBehind,
} from './inPage'
import { motionFile, motionPlan } from './motion'
import { motionFinished, motionItems, motionPlayed, unmarkMotion, virtualClock } from './motionInPage'
import { holdFocusForScript, inputs, replayFor, runScript, scriptOf, withoutPlay } from './plays'

const conformance = resolve(import.meta.dir, '..')
const repository = resolve(conformance, '../../..')
const kit = join(repository, 'packages/ui')

/** Stops, saying why. */
const fail = (why: string): never => {
  console.error(`capture: ${why}`)
  process.exit(1)
}

/* ---- Options ---------------------------------------------------------------------------------------------------- */

const options = (() => {
  const given = new Map<string, string[]>()
  const flags = new Set<string>()
  const argv = process.argv.slice(2)
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index]!
    if (!arg.startsWith('--')) fail(`what is ${arg}? Every option is a --flag`)
    const [name = '', inline] = arg.slice(2).split('=', 2)
    if (name === 'build' || name === 'no-focus' || name === 'no-motion') {
      flags.add(name)
      continue
    }
    index += inline === undefined ? 1 : 0
    const value = inline ?? argv[index] ?? fail(`--${name} needs a value`)
    given.set(name, [...(given.get(name) ?? []), value])
  }
  const known = new Set(['stories', 'themes', 'scales', 'variants', 'viewport', 'pages', 'timeout', 'static', 'out', 'plays', 'scrollbars'])
  for (const name of given.keys()) if (!known.has(name)) fail(`there is no --${name}`)
  const list = (name: string, fallback: string) =>
    (given.get(name) ?? [fallback])
      .flatMap((one) => one.split(','))
      .map((one) => one.trim())
      .filter(Boolean)
  const one = (name: string, fallback: string) => given.get(name)?.at(-1) ?? fallback
  const themes = list('themes', 'light,dark').map((theme) =>
    theme === 'light' || theme === 'dark' ? theme : fail(`a theme is light or dark, not ${theme}`),
  )
  const scales = list('scales', '1').map(Number)
  for (const scale of scales) if (!(scale > 0)) fail('a scale is a number of device pixels per CSS pixel')
  const variants = list('variants', 'none').map((set) => {
    const each = set === 'none' ? [] : set.split('+')
    for (const variant of each) {
      if (!isVariant(variant)) fail(`there is no variant ${variant}: w<px>, reduced, nohover, inactive or pseudo`)
    }
    if (each.filter((variant) => variant.startsWith('w')).length > 1) fail(`${set} gives two widths`)
    return orderVariants(each)
  })
  const [width = 0, height = 0] = one('viewport', '900x900').split('x').map(Number)
  if (!(width > 0 && height > 0)) fail('--viewport is WIDTHxHEIGHT in CSS pixels, such as 900x900')
  const pages = Number(one('pages', '3'))
  // The machine is shared: a few pages at once is as many as it should give one capture.
  if (!(pages >= 1 && pages <= 3)) fail('--pages is 1, 2 or 3')
  return {
    stories: list('stories', '*'),
    themes,
    scales,
    variants,
    viewport: { width, height },
    pages,
    timeout: Number(one('timeout', '20000')),
    focus: !flags.has('no-focus'),
    motion: !flags.has('no-motion'),
    staticDir: resolve(one('static', join(conformance, 'out/storybook'))),
    out: resolve(one('out', join(conformance, 'out/web'))),
    build: flags.has('build'),
    // Every story with its scrollbars, not only those about them, as the native side's `--scrollbars shown` has them.
    scrollbars: one('scrollbars', 'hidden') === 'shown',
    plays: given.has('plays') ? (inputs.find((input) => input === one('plays', '')) ?? fail('--plays is real or testing-library')) : null,
  }
})()

/* ---- The Storybook, built and served ---------------------------------------------------------------------------- */

/** What the Storybook is made of: the kit, and the packages it takes its words and documents from. */
const madeOf = ['ui', 'words', 'documents', 'contracts', 'testing'].map((name) => join(repository, 'packages', name))
/** The first file under a folder written since a moment, if one was. */
const writtenSince = (folder: string, moment: number): string | undefined => {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    if (entry.name === 'node_modules' || entry.name === 'tests') continue
    const path = join(folder, entry.name)
    const found = entry.isDirectory() ? writtenSince(path, moment) : entry.isFile() && statSync(path).mtimeMs > moment ? path : undefined
    if (found) return found
  }
  return undefined
}
const built = join(options.staticDir, 'index.json')
const own = options.staticDir === join(conformance, 'out/storybook')
const changed = own && existsSync(built) ? madeOf.map((folder) => writtenSince(folder, statSync(built).mtimeMs)).find(Boolean) : undefined
if (changed) process.stdout.write(`capture: ${relative(repository, changed)} has changed since the Storybook was built\n`)

if (options.build || changed || !existsSync(built)) {
  process.stdout.write(`capture: building the kit's Storybook into ${relative(process.cwd(), options.staticDir) || '.'}\n`)
  const made = spawnSync('bunx', ['storybook', 'build', '--output-dir', options.staticDir, '--quiet'], { cwd: kit, stdio: 'inherit' })
  if (made.status !== 0) fail('the Storybook build failed')
}

// Served with a long cache life, so each page that opens a story reuses the bundles it compiled for the last.
const server = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  async fetch(request) {
    let path = decodeURIComponent(new URL(request.url).pathname)
    if (path.endsWith('/')) path += 'index.html'
    const local = resolve(options.staticDir, `.${path}`)
    if (local !== options.staticDir && !local.startsWith(options.staticDir + sep)) return new Response('Not found', { status: 404 })
    const file = Bun.file(local)
    if (!(await file.exists())) return new Response('Not found', { status: 404 })
    return new Response(file, { headers: { 'cache-control': 'public, max-age=86400' } })
  },
})
const origin = `http://127.0.0.1:${server.port}`

/* ---- The cases -------------------------------------------------------------------------------------------------- */

interface Entry {
  readonly id: string
  readonly type: string
}

const glob = (pattern: string) =>
  new RegExp(
    `^${pattern
      .replace(/[.+^${}()|[\]\\]/g, '\\$&')
      .replace(/\*/g, '.*')
      .replace(/\?/g, '.')}$`,
  )
const patterns = options.stories.map(glob)
const index = JSON.parse(readFileSync(join(options.staticDir, 'index.json'), 'utf8')) as { entries: Record<string, Entry> }
const stories = Object.values(index.entries)
  .filter((entry) => entry.type === 'story' && patterns.some((pattern) => pattern.test(entry.id)))
  .map((entry) => entry.id)
if (stories.length === 0) fail(`no story's id matches ${options.stories.join(', ')}`)

interface Wanted {
  readonly story: string
  readonly theme: 'light' | 'dark'
  readonly scale: number
  readonly variants: readonly string[]
}

const keyOf = (wanted: Wanted) => caseKey(wanted.story, wanted.theme, wanted.scale, wanted.variants)
const widthOf = (variants: readonly string[]) => {
  const wide = variants.find((variant) => /^w\d+$/.test(variant))
  return wide ? Number(wide.slice(1)) : options.viewport.width
}

/* ---- What DevTools reads ---------------------------------------------------------------------------------------- */

interface AxValue {
  readonly type: string
  readonly value?: unknown
}

interface AxNode {
  readonly nodeId: string
  readonly ignored: boolean
  readonly role?: AxValue
  readonly name?: AxValue
  readonly description?: AxValue
  readonly value?: AxValue
  readonly properties?: readonly { readonly name: string; readonly value: AxValue }[]
  readonly childIds?: readonly string[]
  readonly parentId?: string
  readonly backendDOMNodeId?: number
}

interface DomNode {
  readonly nodeType: number
  readonly nodeName: string
  readonly nodeValue: string
  readonly backendNodeId: number
  readonly attributes?: readonly string[]
  readonly children?: readonly DomNode[]
  readonly shadowRoots?: readonly DomNode[]
  readonly pseudoElements?: readonly (DomNode & { readonly pseudoType?: string })[]
  readonly contentDocument?: DomNode
}

type Quad = readonly number[]

const quadBox = (quad: Quad): Box => {
  const xs = [0, 2, 4, 6].map((at) => quad[at] ?? 0)
  const ys = [1, 3, 5, 7].map((at) => quad[at] ?? 0)
  const left = Math.min(...xs)
  const top = Math.min(...ys)
  return { x: left, y: top, width: Math.max(...xs) - left, height: Math.max(...ys) - top }
}

/** A node's border box, in the frame: its box model, or for one with none of its own (inline, broken over lines) its quads. */
const boxOf = async (cdp: CDPSession, backendNodeId: number | undefined): Promise<Box | null> => {
  if (backendNodeId === undefined) return null
  try {
    const { model } = await cdp.send('DOM.getBoxModel', { backendNodeId })
    return quadBox(model.border)
  } catch {
    try {
      const { quads } = await cdp.send('DOM.getContentQuads', { backendNodeId })
      return union(quads.map(quadBox))
    } catch {
      return null
    }
  }
}

const attribute = (node: DomNode, name: string) => {
  const attributes = node.attributes ?? []
  for (let index = 0; index < attributes.length; index += 2) if (attributes[index] === name) return attributes[index + 1]
  return undefined
}

/*
 * The page's whole tree, as DevTools has it (the browser's own shadow trees and pseudo-elements included), read once
 * for what the accessibility tree doesn't say: each element's layer, its parent, its `aria-current`, and the marked
 * elements markForDevTools asked it to find.
 */
const readDom = async (cdp: CDPSession) => {
  const { root } = (await cdp.send('DOM.getDocument', { depth: -1, pierce: true })) as { root: DomNode }
  const layerOf = new Map<number, number>()
  const parentOf = new Map<number, number>()
  const currentOf = new Map<number, string>()
  const byMark = new Map<number, DomNode>()
  const byMotion = new Map<number, number>()
  const walk = (node: DomNode, layer: number, parent: number | null) => {
    const own = Number(attribute(node, 'data-conformance-layer') ?? layer)
    layerOf.set(node.backendNodeId, own)
    if (parent !== null) parentOf.set(node.backendNodeId, parent)
    const current = attribute(node, 'aria-current')
    if (current !== undefined && current !== 'false') currentOf.set(node.backendNodeId, current === '' ? 'true' : current)
    const mark = attribute(node, 'data-conformance')
    if (mark !== undefined) byMark.set(Number(mark), node)
    const moving = attribute(node, 'data-conformance-motion')
    if (moving !== undefined) byMotion.set(Number(moving), node.backendNodeId)
    for (const child of [...(node.children ?? []), ...(node.shadowRoots ?? [])]) walk(child, own, node.backendNodeId)
    if (node.contentDocument) walk(node.contentDocument, own, node.backendNodeId)
  }
  walk(root, 0, null)
  return { layerOf, parentOf, currentOf, byMark, byMotion }
}

type Dom = Awaited<ReturnType<typeof readDom>>

const property = (node: AxNode, name: string) => node.properties?.find((one) => one.name === name)?.value.value

/** The README's states, from Chromium's properties of a node. */
const statesOf = (node: AxNode): State[] => {
  const found: State[] = []
  const checked = property(node, 'checked')
  if (checked === 'true' || checked === true) found.push('checked')
  if (checked === 'mixed') found.push('mixed')
  const pressed = property(node, 'pressed')
  if (pressed === 'true' || pressed === true) found.push('pressed')
  if (pressed === 'mixed' && !found.includes('mixed')) found.push('mixed')
  const expanded = property(node, 'expanded')
  if (expanded === true) found.push('expanded')
  if (expanded === false) found.push('collapsed')
  for (const name of ['selected', 'disabled', 'focused', 'readonly', 'required', 'busy', 'modal', 'multiline'] as const) {
    if (property(node, name) === true) found.push(name)
  }
  const invalid = property(node, 'invalid')
  if (invalid !== undefined && invalid !== 'false' && invalid !== false) found.push('invalid')
  return found.toSorted()
}

/** A field's value as text; a range's is its `aria-valuetext` where it has one, else its number. */
const valueOf = (node: AxNode, role: string): string | null => {
  if (!valued.has(role)) return null
  const text = property(node, 'valuetext')
  if (typeof text === 'string' && text !== '') return text
  const value = node.value?.value
  return typeof value === 'string' || typeof value === 'number' ? String(value) : null
}

/** The README's props, only those present: Chromium's, and `aria-current`, which its accessibility tree leaves out. */
const propsOf = (node: AxNode, role: string, dom: Dom): Record<string, string | number> => {
  const found: Record<string, string | number> = {}
  const current = node.backendDOMNodeId === undefined ? undefined : dom.currentOf.get(node.backendDOMNodeId)
  if (current !== undefined) found.current = current
  const popup = property(node, 'hasPopup')
  if (typeof popup === 'string' && popup !== 'false') found.haspopup = popup
  const live = property(node, 'live')
  if (typeof live === 'string' && live !== 'off') found.live = live
  if (ranged.has(role)) {
    const min = property(node, 'valuemin')
    const max = property(node, 'valuemax')
    const now = node.value?.value
    if (typeof min === 'number') found.valuemin = min
    if (typeof max === 'number') found.valuemax = max
    if (typeof now === 'number') found.valuenow = now
  }
  return found
}

interface Read {
  readonly node: CaseNode
  /** The element it is, to find focus on. */
  readonly backendNodeId: number | undefined
}

/** A protocol value as text: a name, a description; anything else is none. */
const textOf = (value: unknown) => (typeof value === 'string' ? value : typeof value === 'number' ? String(value) : '')

/*
 * The meaningful nodes of the page's accessibility tree, in its order, with their boxes in the frame, each in its
 * layer (the overlay its element is in, numbered 1, 2, … over the layers that have any) and with its depth counted
 * within that layer.
 */
const readNodes = async (cdp: CDPSession, dom: Dom): Promise<Read[]> => {
  const { nodes } = (await cdp.send('Accessibility.getFullAXTree')) as unknown as { nodes: AxNode[] }
  const byId = new Map(nodes.map((node) => [node.nodeId, node]))
  const kept: { node: AxNode; role: string; name: string; depth: number; layer: number }[] = []
  const walk = (node: AxNode, above: readonly number[]) => {
    let below = above
    if (!node.ignored && node.role) {
      const role = ariaRole(textOf(node.role.value))
      const name = collapseSpace(textOf(node.name?.value))
      if (meaningful(role, name, property(node, 'focusable') === true)) {
        const layer = node.backendDOMNodeId === undefined ? (above.at(-1) ?? 0) : (dom.layerOf.get(node.backendDOMNodeId) ?? 0)
        kept.push({ node, role, name, layer, depth: above.filter((one) => one === layer).length })
        below = [...above, layer]
      }
    }
    for (const child of node.childIds ?? []) {
      const found = byId.get(child)
      if (found) walk(found, below)
    }
  }
  for (const root of nodes.filter((node) => node.parentId === undefined)) walk(root, [])
  const numbered = [...new Set(kept.map((one) => one.layer).filter((layer) => layer > 0))].toSorted((a, b) => a - b)
  const boxes = await Promise.all(kept.map(({ node }) => boxOf(cdp, node.backendDOMNodeId)))
  return kept.map(({ node, role, name, depth, layer }, at) => ({
    node: {
      role,
      name,
      description: collapseSpace(textOf(node.description?.value)),
      value: valueOf(node, role),
      level: role === 'heading' ? Number(property(node, 'level') ?? 0) || null : null,
      states: statesOf(node),
      props: propsOf(node, role, dom),
      box: boxes[at] ?? { x: 0, y: 0, width: 0, height: 0 },
      depth,
      layer: layer === 0 ? 0 : numbered.indexOf(layer) + 1,
    },
    backendNodeId: node.backendDOMNodeId,
  }))
}

/*
 * What a field and generated content paint, measured through DevTools: the page can't reach a field's value or
 * placeholder (they're in the browser's own shadow tree) or measure a ::before. Each marked element's pseudo-element,
 * or each text node of its own shadow tree, is measured as quads.
 */
const readExtras = async (cdp: CDPSession, marked: ReturnType<typeof markForDevTools>, dom: Dom): Promise<ExtraPiece[]> => {
  const quadsOf = async (backendNodeId: number) => {
    try {
      const { quads } = await cdp.send('DOM.getContentQuads', { backendNodeId })
      return quads.map(quadBox).filter((box) => box.width > 0 && box.height > 0)
    } catch {
      return []
    }
  }
  const ltrb = (box: Box) => ({ left: box.x, top: box.y, right: box.x + box.width, bottom: box.y + box.height })
  /*
   * Which of a text node's line boxes each of its characters is painted in: the node is in the browser's own shadow
   * tree, which the page can't reach but DevTools can hand a function. A character belongs to the box its middle is
   * in; one with no box of its own (a line break, a space the wrap swallowed) to the line before it.
   */
  const linesOf = async (backendNodeId: number, rects: readonly Box[]): Promise<{ text: string; rect: Box }[] | null> => {
    try {
      const { object } = await cdp.send('DOM.resolveNode', { backendNodeId })
      if (!object.objectId) return null
      const { result } = await cdp.send('Runtime.callFunctionOn', {
        objectId: object.objectId,
        returnByValue: true,
        arguments: [{ value: rects.map((rect) => [rect.y, rect.y + rect.height]) }],
        functionDeclaration: `function (bands) {
          const range = document.createRange()
          const lines = bands.map(() => ({ text: '', left: Infinity, right: -Infinity }))
          let at = 0
          let line = 0
          for (const character of this.data) {
            range.setStart(this, at)
            range.setEnd(this, at + character.length)
            at += character.length
            const box = [...range.getClientRects()].find((rect) => rect.width > 0 && rect.height > 0)
            if (box) {
              const middle = (box.top + box.bottom) / 2
              const found = bands.findIndex(([top, bottom]) => middle >= top && middle < bottom)
              if (found >= 0) line = found
              if (character.trim() !== '') {
                lines[line].left = Math.min(lines[line].left, box.left)
                lines[line].right = Math.max(lines[line].right, box.right)
              }
            }
            lines[line].text += character
          }
          return lines
        }`,
      })
      await cdp.send('Runtime.releaseObject', { objectId: object.objectId }).catch(() => undefined)
      const lines = result.value as { text: string; left: number | null; right: number | null }[]
      if (!Array.isArray(lines) || lines.length !== rects.length) return null
      // A line's box is from its first printed character to its last, in the line box DevTools gave.
      return lines.map((line, at) => {
        const rect = rects[at]!
        const printed = typeof line.left === 'number' && typeof line.right === 'number' && line.right > line.left
        return {
          text: line.text.replace(/\s+/g, ' ').trim(),
          rect: printed ? { x: line.left!, y: rect.y, width: line.right! - line.left!, height: rect.height } : rect,
        }
      })
    } catch {
      return null
    }
  }
  const pieces: ExtraPiece[] = []
  for (const { mark, where, text, color, ink } of marked.generated) {
    const pseudo = dom.byMark.get(mark)?.pseudoElements?.find((one) => one.pseudoType === where)
    if (!pseudo) continue
    const rects = union(await quadsOf(pseudo.backendNodeId))
    if (!rects) continue
    const words = ink ? { x: rects.x + ink.left, y: rects.y + ink.top, width: ink.width, height: ink.height } : rects
    pieces.push({ mark, where, text, color, rects: [ltrb(words)] })
  }
  for (const { mark, password } of marked.fields) {
    const texts: { node: DomNode; placeholder: boolean }[] = []
    const gather = (node: DomNode, placeholder: boolean) => {
      const inPlaceholder =
        placeholder || attribute(node, 'pseudo') === '-webkit-input-placeholder' || attribute(node, 'id') === 'placeholder'
      if (node.nodeType === 3 && node.nodeValue.trim() !== '') texts.push({ node, placeholder: inPlaceholder })
      for (const child of [...(node.children ?? []), ...(node.shadowRoots ?? [])]) gather(child, inPlaceholder)
    }
    for (const shadow of dom.byMark.get(mark)?.shadowRoots ?? []) gather(shadow, false)
    for (const { node, placeholder } of texts) {
      const rects = await quadsOf(node.backendNodeId)
      const whole = union(rects)
      if (!whole) continue
      const value = node.nodeValue
      // A field's text over several lines is read line by line, as it is painted (README, "A Text is one line of
      // painted text"): each of its line boxes with the characters in it, where the browser says which those are. One
      // line with spaces at an end is read so too, since its box runs from its first printed character to its last.
      const shown = (text: string) => (password && !placeholder ? '•'.repeat([...new Intl.Segmenter().segment(text)].length) : text)
      const lines = rects.length > 1 || value !== value.trim() ? await linesOf(node.backendNodeId, rects) : null
      if (lines) {
        for (const line of lines) {
          if (line.text !== '') pieces.push({ mark, where: 'field', text: shown(line.text), placeholder, rects: [ltrb(line.rect)] })
        }
      } else pieces.push({ mark, where: 'field', text: shown(value), placeholder, rects: [ltrb(whole)] })
    }
  }
  return pieces
}

/*
 * Where Tab takes focus from the start: up to 30 presses, each recorded as the node focus is on (the nearest
 * meaningful node at or above the focused element, or -1 when focus is out of the story) and whether its ring shows.
 * It stops when focus comes back to where it started, or to where the first press put it.
 */
const walkFocus = async (page: Page, cdp: CDPSession, nodes: readonly Read[], dom: Dom): Promise<CaseFocus[]> => {
  const indexOf = new Map<number, number>()
  nodes.forEach(({ backendNodeId }, at) => {
    if (backendNodeId !== undefined && !indexOf.has(backendNodeId)) indexOf.set(backendNodeId, at)
  })
  const focused = async () => {
    const { result } = await cdp.send('Runtime.evaluate', { expression: 'document.activeElement', objectGroup: 'focus' })
    if (!result.objectId) return null
    const { node } = await cdp.send('DOM.describeNode', { objectId: result.objectId })
    await cdp.send('Runtime.releaseObjectGroup', { objectGroup: 'focus' })
    return node.backendNodeId
  }
  const nodeAt = (backendNodeId: number | null) => {
    for (let at = backendNodeId; at !== null; at = dom.parentOf.get(at) ?? null) {
      const found = indexOf.get(at)
      if (found !== undefined) return found
    }
    return -1
  }
  const start = (await page.evaluate(focusShown)).away ? null : await focused()
  const walk: CaseFocus[] = []
  let first: number | null | undefined
  for (let press = 0; press < 30; press += 1) {
    await page.keyboard.press('Tab')
    const shown = await page.evaluate(focusShown)
    const now = shown.away ? null : await focused()
    if (now === start || now === first) break
    first ??= now
    walk.push({ index: nodeAt(now), visible: shown.visible })
  }
  return walk
}

const urlOf = ({ story, theme, variants }: Wanted) => {
  // The accessibility addon runs axe after every render unless it's told it's run by hand; it changes nothing shown.
  const globals = encodeURIComponent(`theme:${theme};a11y.manual:!true`)
  const locale = variants.includes('pseudo') ? '&althar-locale=pseudo' : ''
  return `${origin}/iframe.html?id=${encodeURIComponent(story)}&viewMode=story&globals=${globals}${locale}`
}

/** Waits, without keeping the process alive for it once everything else is done. */
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms).unref())

/** A page and its DevTools session. */
interface Tab {
  readonly page: Page
  readonly cdp: CDPSession
}

/** When a story that never settles is read, in ms from its first frame: the clock stops there on both sides (held.json). */
const heldAt = new Map(held.map(({ story, at }) => [story, at]))

/**
 * Takes the mouse off a page just opened. Chromium has the mouse nobody moved at a new page's corner, wherever it was on the
 * last, and hovers what comes to lie there: a board's first lane, its button shown.
 */
const mouseOff = (page: Page) => page.mouse.move(-1, -1)

/** What the motion capture made of a case: motion.json written, nothing that moved, or an error (motion-error.txt). */
type MotionResult = 'moving' | 'still' | 'failed'

/*
 * What a story does over time (README, `motion.json`): the story opened again in a page on the motion clock
 * (motionInPage.ts, with the document's timeline frozen so only the clock moves its animations), from its first
 * frame through its play to where it settles, and what moved written as motion.json. Its nodes are read as the still
 * capture reads them, so an index names the same node in case.json; where the two trees differ, the file says so.
 */
const captureMotion = async (
  tab: Tab,
  wanted: Wanted,
  folder: string,
  stillNodes: readonly CaseNode[] | null,
  script: ReturnType<typeof scriptOf>,
): Promise<MotionResult> => {
  const { page, cdp } = tab
  await page.goto(script ? withoutPlay(urlOf(wanted)) : urlOf(wanted), { waitUntil: 'domcontentloaded', timeout: options.timeout })
  await mouseOff(page)
  if (script) {
    // The script is the play: once the story is drawn (the clock holds at its first frame until the script starts).
    const until = performance.now() + options.timeout
    while (!(await page.evaluate(() => (document.getElementById('storybook-root')?.childElementCount ?? 0) > 0))) {
      if (performance.now() > until) throw new Error('the story was never drawn on the motion clock')
      await sleep(20)
    }
    // One that stops on the clock has moved what it moved until then. What the script waits for after its last step is
    // on the clock too, which stops once it has every sample.
    const run = runScript(page, wanted.story, script, 'testing-library').catch(() =>
      page.evaluate(() => ((window as unknown as { __played: boolean }).__played = true)).catch(() => undefined),
    )
    await Promise.race([run, page.evaluate(motionFinished)])
  }
  const outcome = await page.evaluate(motionFinished)
  if (outcome.error) throw new Error(`the motion clock stopped: ${outcome.error}`)
  if (!outcome.started) throw new Error('the story was never drawn on the motion clock')
  const again = replayFor(script, outcome.threw, () => scriptOf(wanted.story))
  if (again) return captureMotion(tab, wanted, folder, stillNodes, again)
  const measured = await page.evaluate(motionItems)
  if (measured.length === 0) {
    await page.evaluate(unmarkMotion)
    return 'still'
  }
  const story = await page.evaluate(describeStory)
  const dom = await readDom(cdp)
  const nodes = await readNodes(cdp, dom)
  await page.evaluate(unmarkMotion)
  const indexOf = new Map<number, number>()
  nodes.forEach(({ backendNodeId }, at) => {
    if (backendNodeId !== undefined && !indexOf.has(backendNodeId)) indexOf.set(backendNodeId, at)
  })
  const nodeOf = (mark: number) => {
    const backend = dom.byMotion.get(mark)
    const index = backend === undefined ? undefined : indexOf.get(backend)
    const node = index === undefined ? undefined : nodes[index]?.node
    return index === undefined || !node ? null : { index, words: { role: node.role, name: node.name } }
  }
  const words = (list: readonly CaseNode[]) => list.map((node) => `${node.role} ${node.name}`).join('\n')
  const treeDiffers = stillNodes !== null && words(nodes.map(({ node }) => node)) !== words(stillNodes)
  const motion = motionFile(outcome, measured, nodeOf, story.root, treeDiffers)
  writeFileSync(join(folder, 'motion.json'), `${JSON.stringify(motion, null, 2)}\n`)
  return 'moving'
}

interface Outcome {
  readonly kind: 'captured' | 'error'
  readonly settled?: boolean
  readonly looping?: boolean
  readonly motion?: MotionResult
}

/** A case as it is on its page now: what it shows, and its picture. */
const read = async ({ page, cdp }: Tab, wanted: Wanted, folder: string, said: Record<string, unknown>) => {
  const shot = await page.screenshot({ type: 'png', caret: 'hide' })
  const story = await page.evaluate(describeStory)
  const marked = await page.evaluate(markForDevTools)
  const dom = await readDom(cdp)
  const nodes = await readNodes(cdp, dom)
  const extras = await readExtras(cdp, marked, dom)
  const lines = await page.evaluate(readTexts, extras)
  const texts: CaseText[] = readingOrder(lines.map((line) => ({ ...line, box: relativeTo(line.box, story.root) })))
  const caseNodes: CaseNode[] = nodes.map(({ node }) => ({ ...node, box: relativeTo(node.box, story.root) }))
  // Last, since it moves focus and may scroll: everything else is read by then.
  const focus = options.focus ? await walkFocus(page, cdp, nodes, dom) : null
  const written = {
    story: wanted.story,
    theme: wanted.theme,
    scale: wanted.scale,
    viewport: { width: widthOf(wanted.variants), height: options.viewport.height },
    layout: story.layout,
    root: roundBox(story.root),
    nodes: caseNodes,
    texts,
    ...(focus ? { focus } : {}),
    ...said,
  }
  writeFileSync(join(folder, 'case.json'), `${JSON.stringify(written, null, 2)}\n`)
  writeFileSync(join(folder, 'shot.png'), shot)
  return caseNodes
}

/*
 * A story that never settles (held.json), read once the motion clock has stopped at its time, and what moved until
 * then: the page is the clock's own, which nothing moves on from there.
 */
const captureHeld = async (tab: Tab, wanted: Wanted, folder: string): Promise<Outcome> => {
  const { page } = tab
  // Its motion first: it opens the page, and its walk of Tab comes last.
  const motion = await captureMotion(tab, wanted, folder, null, undefined)
  // One whose play is still going there would be read halfway through it.
  if (!(await page.evaluate(motionPlayed))) throw new Error('its play is not done where it is held')
  await read(tab, wanted, folder, { settled: true })
  return { kind: 'captured', settled: true, looping: false, ...(options.motion ? { motion } : {}) }
}

const capture = async (
  page: Page,
  cdp: CDPSession,
  wanted: Wanted,
  motionTab: () => Promise<Tab>,
  holdTab: (at: number) => Promise<Tab>,
): Promise<Outcome> => {
  const folder = join(options.out, keyOf(wanted))
  rmSync(folder, { recursive: true, force: true })
  mkdirSync(folder, { recursive: true })
  const pageErrors: string[] = []
  const heard = (error: Error) => pageErrors.push(error.stack ?? error.message)
  page.on('pageerror', heard)
  const at = heldAt.get(wanted.story)
  try {
    if (at !== undefined) {
      const tab = await holdTab(at)
      tab.page.on('pageerror', heard)
      return await captureHeld(tab, wanted, folder).finally(() => tab.page.close())
    }
    let script = options.plays ? scriptOf(wanted.story) : undefined
    const draw = async () => {
      await page.goto(script ? withoutPlay(urlOf(wanted)) : urlOf(wanted), { waitUntil: 'domcontentloaded', timeout: options.timeout })
      await mouseOff(page)
      return page.waitForFunction(renderPhase, wanted.story, { timeout: options.timeout, polling: 50 }).then((handle) => handle.jsonValue())
    }
    let phase = await draw()
    // A play that threw stopped short, and what it left isn't what it shows: user-event refuses what a pointer does
    // well enough (a menu that takes a press once its row is hovered, a file dropped). Its script plays it as a person
    // does.
    const threw = script || phase !== 'finished' ? null : await page.evaluate(playThrew)
    if (threw && (script = scriptOf(wanted.story))) phase = await draw()
    if (phase !== 'finished') {
      const shown = await page.evaluate(shownError)
      const why = shown.missing ? 'Storybook has no such story' : shown.text || `the render ended ${phase}`
      writeFileSync(join(folder, 'error.txt'), `${[why, ...pageErrors].join('\n\n')}\n`)
      return { kind: 'error' }
    }
    // How the play went, where its script ran: one that fails throws, and the case is an error (below).
    const ran = script ? await runScript(page, wanted.story, script, options.plays ?? 'real') : undefined
    if (options.plays && ran?.failed) throw new Error(ran.failed.why)
    // Its script stopped too, or it has none: the page can't do what the play asks of it, so native is held to go no
    // further (compare.ts).
    const played = ran ?? (threw ? { unread: 0, calls: 0, synthetic: 0, failed: { step: -1, why: threw } } : undefined)
    const toStop = script && ran?.failed ? script.slice(0, ran.failed.step) : script
    if (wanted.variants.includes('inactive')) await page.evaluate(blurWindow)
    await page.evaluate(loaded, 5000)
    const { settled, infinite, looping } = await page.evaluate(settle, { rounds: 8, scriptWait: 1000 })
    const moved = options.motion && (await page.evaluate(movedSoFar)) > 0
    await page.evaluate(loaded, 2000)
    // The page a play left scrolled (focus moved to what is further down it) is read from its top: a native window's
    // page is the window, which never scrolls.
    await page.evaluate(() => scrollTo({ left: 0, top: 0, behavior: 'instant' }))
    const caseNodes = await read({ page, cdp }, wanted, folder, {
      settled,
      ...(infinite > 0 ? { infinite } : {}),
      ...(looping ? { looping } : {}),
      ...(played ? { play: played } : {}),
    })
    let motion: MotionResult | undefined
    if (moved) {
      const began = performance.now()
      await page.evaluate(keepLateModules)
      motion = await captureMotion(await motionTab(), wanted, folder, caseNodes, toStop).catch((error: unknown) => {
        const why = error instanceof Error ? (error.stack ?? error.message) : String(error)
        writeFileSync(join(folder, 'motion-error.txt'), `${why}\n`)
        return 'failed' as const
      })
      motionSeconds += (performance.now() - began) / 1000
    }
    return { kind: 'captured', settled, looping, ...(motion ? { motion } : {}) }
  } catch (error) {
    const why = error instanceof Error ? (error.stack ?? error.message) : String(error)
    writeFileSync(join(folder, 'error.txt'), `${[why, ...pageErrors].join('\n\n')}\n`)
    return { kind: 'error' }
  } finally {
    page.off('pageerror', heard)
  }
}

/* ---- The run ---------------------------------------------------------------------------------------------------- */

/*
 * The first Playwright whose Chromium is installed: this package's own, else one on the module path. A Playwright
 * only drives the Chromium of its release, and a machine may have only an older one's.
 */
const findChromium = (): BrowserType => {
  const places = [import.meta.dir, ...(process.env.NODE_PATH ?? '').split(delimiter).filter(Boolean)]
  const tried: string[] = []
  for (const place of places) {
    try {
      const found = createRequire(join(place, 'noop.js'))('playwright') as typeof import('playwright')
      const executable = found.chromium.executablePath()
      if (existsSync(executable)) return found.chromium
      tried.push(executable)
    } catch {
      // Not there; the next place may have one.
    }
  }
  return fail(`no Playwright here has its Chromium installed (looked for ${tried.join(', ') || 'Playwright itself'})`)
}

/** The stories about scrollbars, taken with them shown: headless Chromium hides every other story's. */
const SCROLLBARS_SHOWN = 'foundations-scrollbars--'

const chromium = findChromium()
const started = performance.now()
const isShown = (story: string) => options.scrollbars || story.startsWith(SCROLLBARS_SHOWN)
const parts = [
  { stories: stories.filter((story) => !isShown(story)), launch: {} },
  { stories: stories.filter(isShown), launch: { ignoreDefaultArgs: ['--hide-scrollbars'] } },
].filter((part) => part.stories.length > 0)
const tally = { captured: 0, errors: 0, unsettled: 0, looping: 0, moving: 0, still: 0, motionFailed: 0 }
let motionSeconds = 0
const failed: string[] = []
const total = stories.length * options.themes.length * options.scales.length * options.variants.length
let done = 0

/*
 * A page of a context, made ready for its variants, with its DevTools session; made again if a story takes it down.
 * The still capture's watches what the story does in real time; the motion capture's runs on the motion clock, with
 * the document's timeline frozen (its rate 0, kept for every document the page opens) so that only the clock moves it.
 */
const open = async (context: BrowserContext, variants: readonly string[], clock = false, hold?: number): Promise<Tab> => {
  const page = await context.newPage()
  await page.addInitScript(loadPictures)
  await page.addInitScript(watchPage)
  if (clock) await page.addInitScript(virtualClock, hold === undefined ? motionPlan : { ...motionPlan, hold })
  else await page.addInitScript(watchFrames)
  await page.addInitScript(holdFocusForScript)
  // A story that rolls a die rolls the same each time, as native's does, or no two captures of it agree.
  await page.addInitScript(() => {
    const story = new URLSearchParams(location.search).get('id') ?? ''
    if (story.endsWith('--rolling')) Math.random = () => 0
    // Words that come by chance come in even bursts, and never stall.
    if (story === 'thread-reasoning--thinking-then-folding' || story.startsWith('thread-task-thread--')) Math.random = () => 0.5
  })
  await page.addInitScript(seedFields)
  const cdp = await context.newCDPSession(page)
  if (clock) {
    await cdp.send('Animation.enable')
    await cdp.send('Animation.setPlaybackRate', { playbackRate: 0 })
  }
  // A touch screen: no hover, a coarse pointer (`hover: none`, `pointer: coarse`).
  if (variants.includes('nohover')) await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 1 })
  if (variants.includes('inactive')) {
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: false })
    await page.addInitScript(windowBehind)
  }
  return { page, cdp }
}

try {
  for (const part of parts) {
    for (const scale of options.scales) {
      // The scale is the screen's, said as the browser starts, as a Retina Mac's is: only told the page, as emulated,
      // Chromium lays it out in whole CSS px, so a 1.5px outline comes out 1px wide where the app's is 1.5.
      const browser = await chromium.launch({ ...part.launch, args: [`--force-device-scale-factor=${scale}`] })
      for (const variants of options.variants) {
        // One context for each scale and variant: the pixel ratio, the width and reduced motion are the context's.
        const context = await browser.newContext({
          viewport: { width: widthOf(variants), height: options.viewport.height },
          deviceScaleFactor: scale,
          reducedMotion: variants.includes('reduced') ? 'reduce' : 'no-preference',
        })
        const queue: Wanted[] = part.stories.flatMap((story) => options.themes.map((theme) => ({ story, theme, scale, variants })))
        const worker = async () => {
          let tab = await open(context, variants)
          // The motion clock's page, opened the first time a story moves, and again if one takes it down.
          const clock: { tab: Tab | null } = { tab: null }
          const motionTab = async () => {
            if (!clock.tab || clock.tab.page.isClosed()) clock.tab = await open(context, variants, true)
            return clock.tab
          }
          for (let wanted = queue.shift(); wanted; wanted = queue.shift()) {
            const outcome = await Promise.race([
              capture(tab.page, tab.cdp, wanted, motionTab, (hold) => open(context, variants, true, hold)),
              sleep(options.timeout * 3 + (options.motion ? motionPlan.cap * 4 : 0)).then(() => ({ kind: 'stuck' }) as const),
            ])
            if (outcome.kind === 'stuck' || tab.page.isClosed()) {
              const folder = join(options.out, keyOf(wanted))
              mkdirSync(folder, { recursive: true })
              writeFileSync(join(folder, 'error.txt'), 'the page stopped answering while the story was captured\n')
              await tab.page.close().catch(() => undefined)
              await clock.tab?.page.close().catch(() => undefined)
              clock.tab = null
              tab = await open(context, variants)
            }
            if (outcome.kind === 'captured') {
              tally.captured += 1
              if (!outcome.settled) tally.unsettled += 1
              if (outcome.looping) tally.looping += 1
              if (outcome.motion === 'moving') tally.moving += 1
              if (outcome.motion === 'still') tally.still += 1
              if (outcome.motion === 'failed') tally.motionFailed += 1
            } else {
              tally.errors += 1
              failed.push(keyOf(wanted))
            }
            done += 1
            if (process.stdout.isTTY) process.stdout.write(`\r${done}/${total}`)
            else if (done % 100 === 0) process.stdout.write(`${done}/${total}\n`)
          }
          await tab.page.close().catch(() => undefined)
          await clock.tab?.page.close().catch(() => undefined)
        }
        await Promise.all(Array.from({ length: Math.min(options.pages, queue.length) }, worker))
        await context.close()
      }
      await browser.close()
    }
  }
} finally {
  await server.stop(true)
}

const seconds = (performance.now() - started) / 1000
if (process.stdout.isTTY) process.stdout.write('\n')
const variantWords = options.variants.map((variants) => (variants.length > 0 ? variants.join('+') : 'none')).join(', ')
const errorLines =
  failed.length > 0
    ? [
        '  errors:',
        ...failed.slice(0, 20).map((key) => `    ${key}`),
        ...(failed.length > 20 ? [`    … and ${failed.length - 20} more`] : []),
      ]
    : []
process.stdout.write(
  `${[
    `capture: ${total} cases (${stories.length} stories × ${options.themes.join(', ')} × scale ${options.scales.join(', ')} × variants ${variantWords})`,
    `  ${tally.captured} captured, ${tally.errors} errors, ${tally.unsettled} not settled (${tally.looping} animating from script)`,
    ...(options.motion
      ? [
          `  motion: ${tally.moving} with motion.json, ${tally.still} moved but nothing to sample, ${tally.motionFailed} failed (motion-error.txt); ${motionSeconds.toFixed(1)} s on the clock`,
        ]
      : []),
    `  ${seconds.toFixed(1)} s, ${(total / seconds).toFixed(2)} cases a second, ${options.pages} pages${options.focus ? ', with focus walks' : ''}`,
    `  in ${relative(process.cwd(), options.out) || '.'}`,
    ...errorLines,
  ].join('\n')}\n`,
)
