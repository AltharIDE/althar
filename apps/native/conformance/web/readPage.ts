/*
 * A page as the conformance suite reads one (README, "A case"), through DevTools and the page itself: the accessibility
 * tree's meaningful nodes with their boxes, and the lines of text painted. A story's (capture.ts) and the app's own
 * window (../windows/electron.ts) are read by the same.
 */

import type { CDPSession, Page } from 'playwright'

import { type Box, type CaseNode, type CaseText, collapseSpace, readingOrder, relativeTo, union } from '../compare/case'
import { ariaRole, meaningful, ranged, type State, valued } from '../compare/roles'
import { type ExtraPiece, markForDevTools, readTexts } from './inPage'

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
export const readDom = async (cdp: CDPSession) => {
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

export type Dom = Awaited<ReturnType<typeof readDom>>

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

export interface Read {
  readonly node: CaseNode
  /** The element it is, to find focus on. */
  readonly backendNodeId: number | undefined
}

/** A protocol value as text: a name, a description; anything else is none. */
export const textOf = (value: unknown) => (typeof value === 'string' ? value : typeof value === 'number' ? String(value) : '')

/*
 * The meaningful nodes of the page's accessibility tree, in its order, with their boxes in the frame, each in its
 * layer (the overlay its element is in, numbered 1, 2, … over the layers that have any) and with its depth counted
 * within that layer.
 */
export const readNodes = async (cdp: CDPSession, dom: Dom): Promise<Read[]> => {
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
export const readExtras = async (cdp: CDPSession, marked: ReturnType<typeof markForDevTools>, dom: Dom): Promise<ExtraPiece[]> => {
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

/** What a page shows now, its boxes from the top left of what `rootOf` says is its root. */
export interface PageRead {
  readonly root: Box
  readonly dom: Dom
  readonly nodes: readonly Read[]
  readonly caseNodes: readonly CaseNode[]
  readonly texts: readonly CaseText[]
}

/** The nodes and the lines of text of the page as they are now, from `root`'s top-left corner. */
export const readPage = async (page: Page, cdp: CDPSession, root: Box): Promise<PageRead> => {
  const marked = await page.evaluate(markForDevTools)
  const dom = await readDom(cdp)
  const nodes = await readNodes(cdp, dom)
  const extras = await readExtras(cdp, marked, dom)
  const lines = await page.evaluate(readTexts, extras)
  return {
    root,
    dom,
    nodes,
    caseNodes: nodes.map(({ node }) => ({ ...node, box: relativeTo(node.box, root) })),
    texts: readingOrder(lines.map((line) => ({ ...line, box: relativeTo(line.box, root) }))),
  }
}
