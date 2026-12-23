/*
 * Holds the native gallery's captures to the web's (README, "Passing"): for each case both sides have, the trees,
 * the boxes, the texts, the pixels, the focus walk and the motion, each by its rule; then accepted.json's
 * differences, each with its reason. It writes out/report.md, a line for every case and what failed in words, and for
 * each case that doesn't pass, its frames side by side (out/compare/<story>/<appearance>/side.png: web, native, and
 * their difference).
 *
 *   bun apps/native/conformance/compare/compare.ts [--web <dir>] [--native <dir>] [--out <dir>]
 *     [--accepted <file>] [--cases <glob,…>] [--full]
 *
 * It prints, per component, how many of its cases pass, and a line for each failing case with its first failing rule
 * and why; --full prints every difference of every failing case instead. It also writes out/compare.json, each case's
 * result and the rules it failed, which `bun run ledger` reads.
 *
 * It exits non-zero when a case fails that accepted.json doesn't accept. A case only one side has is listed, not
 * failed: the native side covers the kit a story at a time.
 */

import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'

import {
  appearancePattern,
  type Box,
  type Case,
  type CaseFocus,
  type CaseNode,
  type CaseText,
  collapseSpace,
  type Motion,
  type MotionKey,
  motionKey,
  type MotionValues,
  readingOrder,
} from './case'
import { difference, sideBySide, spots } from './pixels'
import { decodePng, encodePng, type Picture } from './png'
import { ariaRole, impliedStates, meaningful, props as propNames } from './roles'

const conformance = resolve(import.meta.dir, '..')

const fail = (why: string): never => {
  console.error(`compare: ${why}`)
  process.exit(2)
}

const options = (() => {
  const given = new Map<string, string>()
  const argv = process.argv.slice(2)
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index]!
    if (!arg.startsWith('--')) fail(`what is ${arg}? Every option is a --flag`)
    if (arg === '--full') {
      given.set('full', '')
      continue
    }
    const [name = '', inline] = arg.slice(2).split('=', 2)
    index += inline === undefined ? 1 : 0
    given.set(name, inline ?? argv[index] ?? fail(`--${name} needs a value`))
  }
  for (const name of given.keys()) if (!['web', 'native', 'out', 'accepted', 'cases', 'full'].includes(name)) fail(`there is no --${name}`)
  return {
    web: resolve(given.get('web') ?? join(conformance, 'out/web')),
    native: resolve(given.get('native') ?? join(conformance, 'out/native')),
    out: resolve(given.get('out') ?? join(conformance, 'out')),
    accepted: resolve(given.get('accepted') ?? join(conformance, 'accepted.json')),
    cases: given.get('cases'),
    full: given.has('full'),
  }
})()

/* ---- The rules' tolerances (README, "Passing") ----------------------------------------------------------------- */

const nodeSlack = 1
const textSlack = 2
const rootSlack = 1
/** A frame passes with under this share of the pixels it's judged on differing. */
const pixelShare = 0.005
/** A text line's box is masked out of the pixels with this much around it, for glyphs that overhang their line. */
const textMargin = 1
const opacitySlack = 0.02
/** A motion value's tolerance is this share of its range over the web's samples… */
const motionShare = 0.01
/** …and never less than this: both sides round positions to 0.01 px, scale to 0.0001 and turns to 0.01°. */
const motionFloor = { px: 0.02, scale: 0.001, degrees: 0.1 }
/**
 * How far apart the sizes a moving thing settles at may be: two text engines add a line's advances up a few
 * hundredths of a pixel apart. How it gets to its size is still held to the values above.
 */
const motionRest = 0.25
/** Two colours are the same within this much on each 0–255 channel: each side rounds its own conversion to sRGB. */
const colourSlack = 1
/** Rounding: both sides write boxes to 0.01 px, so an edge on the limit may be over it by that. */
const rounding = 0.005
/** How many differences of a rule the report spells out. */
const shown = 5

const rules = ['tree', 'boxes', 'texts', 'pixels', 'focus', 'motion', 'play'] as const
type Rule = (typeof rules)[number]
const isRule = (rule: string): rule is Rule => (rules as readonly string[]).includes(rule)

/* ---- accepted.json ---------------------------------------------------------------------------------------------- */

interface Acceptance {
  /** A case's key, `<story>/<appearance>`, or a glob over keys. */
  readonly case: string
  /** The component the difference belongs to: its entries are frozen once the component is done. */
  readonly component: string
  /** The rules whose failure it accepts. */
  readonly rules?: readonly Rule[]
  /** Of its motion, the parts whose differences it accepts, by name or a glob; without it, the whole of the motion. */
  readonly parts?: readonly string[]
  /** Where `threshold` holds, in CSS pixels of the frame; without one, it holds for all the pixels judged. */
  readonly area?: Box
  /** The share of the area's pixels (or all those judged) that may differ, in place of 0.5%. */
  readonly threshold?: number
  readonly reason: string
  readonly by: string
}

const glob = (pattern: string) =>
  new RegExp(
    `^${pattern
      .replace(/[.+^${}()|[\]\\]/g, '\\$&')
      .replace(/\*/g, '.*')
      .replace(/\?/g, '.')}$`,
  )

const acceptances: Acceptance[] = (() => {
  if (!existsSync(options.accepted)) return []
  const read = JSON.parse(readFileSync(options.accepted, 'utf8')) as unknown
  if (!Array.isArray(read)) return fail(`${relative(process.cwd(), options.accepted)} is a list of accepted differences`)
  return (read as Acceptance[]).map((entry, at) => {
    const where = `accepted.json, entry ${at}`
    const text = (value: unknown) => typeof value === 'string' && value.trim() !== ''
    if (!text(entry.case)) fail(`${where}: which case? (case)`)
    if (!text(entry.component)) fail(`${where}: which component it belongs to (component)`)
    if (!text(entry.reason)) fail(`${where}: every difference accepted says why (reason)`)
    if (!text(entry.by)) fail(`${where}: and who accepted it (by)`)
    for (const rule of entry.rules ?? []) if (!isRule(rule)) fail(`${where}: there is no rule ${String(rule)}`)
    if (entry.threshold !== undefined && !(entry.threshold >= 0 && entry.threshold <= 1))
      fail(`${where}: a threshold is a share, from 0 to 1`)
    if (entry.area && !(entry.area.width > 0 && entry.area.height > 0)) fail(`${where}: an area has a width and a height`)
    if (entry.parts && entry.rules?.join() !== 'motion') fail(`${where}: parts are the motion's, its only rule (rules: motion)`)
    if (!entry.rules?.length && entry.threshold === undefined) fail(`${where}: it accepts nothing (rules, or a threshold)`)
    return entry
  })
})()
const used = new Set<Acceptance>()

/** Whether an entry accepts a difference of `rule`: any, or, where it names parts, one that is of one of them. */
const accepts = (entry: Acceptance, rule: Rule, difference: string) => {
  if (!entry.rules?.includes(rule)) return false
  const part = /part "([^"]+)"/.exec(difference)?.[1]
  return entry.parts === undefined || (part !== undefined && entry.parts.some((one) => glob(one).test(part)))
}

/* ---- Reading a side --------------------------------------------------------------------------------------------- */

/** The cases a side has, by key: each a folder `<story>/<theme>@<scale>[+<variant>…]` with a case.json or an error.txt. */
const casesOf = (side: string) => {
  const found = new Map<string, string>()
  if (!existsSync(side)) return found
  for (const story of readdirSync(side, { withFileTypes: true })) {
    if (!story.isDirectory()) continue
    for (const appearance of readdirSync(join(side, story.name), { withFileTypes: true })) {
      if (!appearance.isDirectory() || !appearancePattern.test(appearance.name)) continue
      const folder = join(side, story.name, appearance.name)
      if (existsSync(join(folder, 'case.json')) || existsSync(join(folder, 'error.txt')))
        found.set(`${story.name}/${appearance.name}`, folder)
    }
  }
  return found
}

const readJson = <T>(file: string): T | null => (existsSync(file) ? (JSON.parse(readFileSync(file, 'utf8')) as T) : null)

/* ---- Words for what differs ------------------------------------------------------------------------------------- */

const article = (role: string) => (/^[aeiou]/.test(role) ? 'an' : 'a')
const named = (node: CaseNode) => `${node.role}${node.name ? ` "${node.name}"` : ''}`
const px = (value: number) => `${Math.round(value * 100) / 100}`
const listed = (values: readonly string[]) => (values.length > 0 ? values.join(', ') : 'none')
const propsText = (props: CaseNode['props']) => {
  const entries = Object.entries(props)
  return entries.length > 0 ? entries.map(([name, value]) => `${name}=${value}`).join(' ') : 'none'
}
const where = (box: Box) => `at ${px(box.x)},${px(box.y)}`

/** The edges of two boxes that are further apart than the slack, in words: `left 16 → 18`. */
const edgesOff = (web: Box, native: Box, slack: number, edges: readonly string[] = ['left', 'top', 'right', 'bottom']) => {
  const all: [string, number, number][] = [
    ['left', web.x, native.x],
    ['top', web.y, native.y],
    ['right', web.x + web.width, native.x + native.width],
    ['bottom', web.y + web.height, native.y + native.height],
  ]
  return all
    .filter(([edge, one, two]) => edges.includes(edge) && Math.abs(one - two) > slack + rounding)
    .map(([edge, one, two]) => `${edge} ${px(one)} → ${px(two)}`)
}

/* ---- The tree --------------------------------------------------------------------------------------------------- */

/*
 * A side's nodes read the one way: each role in ARIA's name with the states its name implies, whitespace collapsed,
 * no value told from an empty one (Chromium leaves an empty field's value out), only the README's props, and only
 * meaningful nodes, each's depth counted again within its layer over those kept. The web's already are; this is for
 * a side that writes its engine's own names.
 */
const normalise = (nodes: readonly CaseNode[]): CaseNode[] => {
  const out: CaseNode[] = []
  const layers = [...new Set(nodes.map((node) => node.layer ?? 0))]
  const kept = new Set<CaseNode>()
  const depths = new Map<CaseNode, number>()
  for (const layer of layers) {
    const ancestors: { depth: number; kept: boolean }[] = []
    for (const node of nodes.filter((one) => (one.layer ?? 0) === layer)) {
      while (ancestors.length > 0 && ancestors.at(-1)!.depth >= node.depth) ancestors.pop()
      const keep = meaningful(ariaRole(node.role), collapseSpace(node.name ?? ''))
      if (keep) {
        kept.add(node)
        depths.set(node, ancestors.filter((one) => one.kept).length)
      }
      ancestors.push({ depth: node.depth, kept: keep })
    }
  }
  for (const node of nodes) {
    if (!kept.has(node)) continue
    const role = ariaRole(node.role)
    const props: Record<string, string | number> = {}
    for (const name of propNames) {
      const value = node.props?.[name]
      if (value !== undefined && value !== null) props[name] = value
    }
    out.push({
      role,
      name: collapseSpace(node.name ?? ''),
      description: collapseSpace(node.description ?? ''),
      value: node.value === null || node.value === undefined || node.value === '' ? null : String(node.value),
      level: role === 'heading' ? (node.level ?? null) : null,
      states: [...new Set([...(node.states ?? []), ...impliedStates(node.role)])].toSorted(),
      props,
      box: node.box,
      depth: depths.get(node) ?? 0,
      layer: node.layer ?? 0,
    })
  }
  return out
}

/** The longest run of nodes two lists share in order, by role and name: the pairs it makes, by index. */
const align = (web: readonly CaseNode[], native: readonly CaseNode[]): [number, number][] => {
  const key = (node: CaseNode) => `${node.role}\u0000${node.name}`
  const n = web.length
  const m = native.length
  if (n * m > 25_000_000) return Array.from({ length: Math.min(n, m) }, (_, at) => [at, at])
  const lengths = new Uint32Array((n + 1) * (m + 1))
  const at = (i: number, j: number) => lengths[i * (m + 1) + j] ?? 0
  for (let i = n - 1; i >= 0; i -= 1) {
    for (let j = m - 1; j >= 0; j -= 1) {
      lengths[i * (m + 1) + j] = key(web[i]!) === key(native[j]!) ? at(i + 1, j + 1) + 1 : Math.max(at(i + 1, j), at(i, j + 1))
    }
  }
  const pairs: [number, number][] = []
  for (let i = 0, j = 0; i < n && j < m;) {
    if (key(web[i]!) === key(native[j]!)) {
      pairs.push([i, j])
      i += 1
      j += 1
    } else if (at(i + 1, j) >= at(i, j + 1)) i += 1
    else j += 1
  }
  return pairs
}

interface Layered {
  readonly layer: number
  readonly web: readonly CaseNode[]
  readonly native: readonly CaseNode[]
  /** Positions in the whole nodes lists, for the words. */
  readonly webAt: readonly number[]
  readonly nativeAt: readonly number[]
  readonly pairs: readonly [number, number][]
}

/** Each layer's nodes on both sides, aligned: layers are compared one by one, as each engine orders them its own way. */
const byLayer = (web: readonly CaseNode[], native: readonly CaseNode[]): Layered[] => {
  const layers = [...new Set([...web, ...native].map((node) => node.layer))].toSorted((a, b) => a - b)
  return layers.map((layer) => {
    const webAt = web.flatMap((node, at) => (node.layer === layer ? [at] : []))
    const nativeAt = native.flatMap((node, at) => (node.layer === layer ? [at] : []))
    const one = webAt.map((at) => web[at]!)
    const two = nativeAt.map((at) => native[at]!)
    return { layer, web: one, native: two, webAt, nativeAt, pairs: align(one, two) }
  })
}

const compareTrees = (layers: readonly Layered[]) => {
  const differences: string[] = []
  for (const { layer, web, native, webAt, nativeAt, pairs } of layers) {
    const inLayer = layer === 0 ? '' : ` in layer ${layer}`
    const pairedWeb = new Map(pairs.map(([one, two]) => [one, two]))
    const pairedNative = new Set(pairs.map(([, two]) => two))
    const extra = (j: number) =>
      `native has ${article(native[j]!.role)} ${named(native[j]!)} [${nativeAt[j]}]${inLayer} that the web hasn't`
    // Walked in the web's order, so the words read down the tree.
    let j = 0
    for (let i = 0; i < web.length; i += 1) {
      const twin = pairedWeb.get(i)
      const one = web[i]!
      if (twin === undefined) {
        differences.push(`${named(one)} [${webAt[i]}]${inLayer} is missing on native`)
        continue
      }
      for (; j < twin; j += 1) if (!pairedNative.has(j)) differences.push(extra(j))
      j = twin + 1
      const two = native[twin]!
      const off: string[] = []
      if (one.description !== two.description)
        off.push(`description ${JSON.stringify(one.description)} → ${JSON.stringify(two.description)}`)
      if (one.value !== two.value) off.push(`value ${JSON.stringify(one.value)} → ${JSON.stringify(two.value)}`)
      if (one.level !== two.level) off.push(`level ${one.level} → ${two.level}`)
      if (one.states.join() !== two.states.join()) off.push(`states ${listed(one.states)} → ${listed(two.states)}`)
      if (propsText(one.props) !== propsText(two.props)) off.push(`props ${propsText(one.props)} → ${propsText(two.props)}`)
      if (one.depth !== two.depth) off.push(`depth ${one.depth} → ${two.depth}`)
      if (off.length > 0) differences.push(`${named(one)} [${webAt[i]}]: ${off.join(', ')}`)
    }
    for (; j < native.length; j += 1) if (!pairedNative.has(j)) differences.push(extra(j))
  }
  return differences
}

/* ---- The texts -------------------------------------------------------------------------------------------------- */

const graphemes = (text: string) => [...new Intl.Segmenter().segment(text)].length

/** Two lines cut with "…" that keep the same words but for one grapheme more or less (README, rule 3). */
const sameCut = (one: string, two: string) => {
  if (!one.endsWith('…') || !two.endsWith('…')) return false
  const a = one.slice(0, -1).trimEnd()
  const b = two.slice(0, -1).trimEnd()
  const [short, long] = a.length <= b.length ? [a, b] : [b, a]
  return long.startsWith(short) && graphemes(long.slice(short.length).trim()) <= 1
}

/*
 * Lines matched by their text, each to the other side's nearest line with the same words, and then a line cut with
 * "…" to one cut a grapheme apart: the texts rule is about what's painted, and two lines a pixel apart in height can
 * fall either way in reading order.
 */
const matchTexts = (web: readonly CaseText[], native: readonly CaseText[]) => {
  const free = new Set(native.map((_, at) => at))
  const pairs: { web: CaseText; native: CaseText; cut: boolean }[] = []
  const nearest = (line: CaseText, same: (one: string, two: string) => boolean) => {
    let best = -1
    let distance = Infinity
    for (const at of free) {
      const other = native[at]!
      if (!same(line.text, other.text)) continue
      const far = Math.hypot(other.box.x - line.box.x, other.box.y - line.box.y)
      if (far < distance) {
        best = at
        distance = far
      }
    }
    return best
  }
  let missing: CaseText[] = []
  for (const line of web) {
    const best = nearest(line, (one, two) => one === two)
    if (best < 0) missing.push(line)
    else {
      free.delete(best)
      pairs.push({ web: line, native: native[best]!, cut: false })
    }
  }
  missing = missing.filter((line) => {
    const best = nearest(line, sameCut)
    if (best < 0) return true
    free.delete(best)
    pairs.push({ web: line, native: native[best]!, cut: true })
    return false
  })
  return { pairs, missing, extra: [...free].map((at) => native[at]!) }
}

const channels = (hex: string) => {
  const digits = hex.replace('#', '')
  const full = digits.length === 3 || digits.length === 4 ? digits.replace(/./g, '$&$&') : digits
  const values = (full.match(/../g) ?? []).map((pair) => Number.parseInt(pair, 16))
  return [values[0] ?? 0, values[1] ?? 0, values[2] ?? 0, values[3] ?? 255]
}
const sameColour = (one: string, two: string) => {
  const a = channels(one)
  const b = channels(two)
  return a.every((value, at) => Math.abs(value - (b[at] ?? 0)) <= colourSlack)
}

/* ---- The pixels ------------------------------------------------------------------------------------------------- */

interface Pixels {
  readonly differences: string[]
  readonly map: Uint8Array | null
  readonly judged: Uint8Array | null
  readonly web: Picture
  readonly native: Picture
}

/*
 * The pixels judged (README, rule 4): inside `root` (both sides', so neither can draw outside the other's unseen),
 * less every text line's box on either side, which rules 2 and 3 hold instead, as two engines anti-alias glyphs their
 * own ways. Each accepted area is judged on its own threshold, and the rest on the README's.
 */
const comparePixels = (web: Case, native: Case, webShot: string, nativeShot: string, accepted: readonly Acceptance[]): Pixels => {
  const one = decodePng(readFileSync(webShot), 'the web frame')
  const two = decodePng(readFileSync(nativeShot), 'the native frame')
  if (one.width !== two.width || one.height !== two.height) {
    return {
      differences: [`the frames are ${one.width}×${one.height} on the web and ${two.width}×${two.height} on native`],
      map: null,
      judged: null,
      web: one,
      native: two,
    }
  }
  const { width, height } = one
  const scale = web.scale
  const judged = new Uint8Array(width * height)
  const fill = (box: Box, value: number, margin = 0) => {
    const left = Math.max(0, Math.floor((box.x - margin) * scale))
    const top = Math.max(0, Math.floor((box.y - margin) * scale))
    const right = Math.min(width, Math.ceil((box.x + box.width + margin) * scale))
    const bottom = Math.min(height, Math.ceil((box.y + box.height + margin) * scale))
    for (let y = top; y < bottom; y += 1) judged.fill(value, y * width + left, Math.max(y * width + left, y * width + right))
  }
  fill(web.root, 1)
  fill(native.root, 1)
  for (const side of [web, native]) {
    for (const line of side.texts) {
      fill({ ...line.box, x: line.box.x + side.root.x, y: line.box.y + side.root.y }, 0, textMargin)
    }
  }
  const { map } = difference(one, two)
  const areas = accepted
    .filter((entry): entry is Acceptance & { area: Box; threshold: number } => entry.threshold !== undefined && entry.area !== undefined)
    .map((entry) => ({
      entry,
      left: Math.floor(entry.area.x * scale),
      top: Math.floor(entry.area.y * scale),
      right: Math.ceil((entry.area.x + entry.area.width) * scale),
      bottom: Math.ceil((entry.area.y + entry.area.height) * scale),
      pixels: 0,
      differing: 0,
    }))
  const whole = accepted.find((entry) => entry.threshold !== undefined && !entry.area)
  let pixels = 0
  let differing = 0
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      if (judged[y * width + x] === 0) continue
      const differs = (map[y * width + x] ?? 0) >= 2
      const area = areas.find((found) => x >= found.left && x < found.right && y >= found.top && y < found.bottom)
      if (area) {
        area.pixels += 1
        if (differs) area.differing += 1
      } else {
        pixels += 1
        if (differs) differing += 1
      }
    }
  }
  const differences: string[] = []
  const share = whole?.threshold ?? pixelShare
  const part = pixels > 0 ? differing / pixels : 0
  if (part >= share) {
    differences.push(
      `${(part * 100).toFixed(2)}% of the pixels judged differ (${differing} of ${pixels}; under ${(share * 100).toFixed(2)}% may)`,
    )
  } else if (whole && part >= pixelShare) used.add(whole)
  for (const area of areas) {
    if (area.pixels === 0) continue
    const areaPart = area.differing / area.pixels
    if (areaPart >= area.entry.threshold) {
      differences.push(
        `${(areaPart * 100).toFixed(2)}% of the accepted area ${where(area.entry.area)} differs (under ${(area.entry.threshold * 100).toFixed(2)}% may)`,
      )
    } else if (areaPart >= pixelShare) used.add(area.entry)
  }
  // Small parts that differ strongly, words among them, which a share of the whole hides. One accepted is not looked at.
  if (!whole) {
    const roots = [web.root, native.root].map((root) =>
      [root.x, root.y, root.x + root.width, root.y + root.height].map((edge) => edge * scale),
    )
    const looked = (left: number, top: number, side: number) =>
      roots.some(([x0 = 0, y0 = 0, x1 = 0, y1 = 0]) => left < x1 && left + side > x0 && top < y1 && top + side > y0) &&
      !areas.some((area) => left < area.right && left + side > area.left && top < area.bottom && top + side > area.top)
    const css = (edge: number) => Math.round(edge / scale)
    const ink = (mean: readonly number[]) => `#${mean.map((channel) => Math.round(channel).toString(16).padStart(2, '0')).join('')}`
    for (const spot of spots(one, two, scale, looked)) {
      differences.push(
        `a spot at ${css(spot.left)}, ${css(spot.top)}, ${css(spot.right - spot.left)}×${css(spot.bottom - spot.top)}, is ${ink(spot.web)} on the web and ${ink(spot.native)} on native (${Math.round(spot.apart)} of 255 apart)`,
      )
    }
  }
  return { differences, map, judged, web: one, native: two }
}

/* ---- Focus and motion ------------------------------------------------------------------------------------------- */

const compareFocus = (web: readonly CaseFocus[] | undefined, native: readonly CaseFocus[] | undefined, nodes: readonly CaseNode[]) => {
  if (!web || !native) return []
  const differences: string[] = []
  const label = (step: CaseFocus | undefined) => {
    if (!step) return 'nothing (the walk had ended)'
    const node = nodes[step.index]
    const on = step.index < 0 ? 'out of the story' : node ? `${named(node)} [${step.index}]` : `[${step.index}]`
    return `${on}${step.visible ? '' : ', no ring'}`
  }
  for (let press = 0; press < Math.max(web.length, native.length); press += 1) {
    const one = web[press]
    const two = native[press]
    if (one && two && one.index === two.index && one.visible !== two.visible) {
      const ring = (shows: boolean) => (shows ? 'shows' : "doesn't show")
      differences.push(
        `Tab ${press + 1}, on ${label({ ...one, visible: true })}: the ring ${ring(one.visible)} on the web and ${ring(two.visible)} on native`,
      )
    } else if (one?.index !== two?.index || one?.visible !== two?.visible)
      differences.push(`Tab ${press + 1}: ${label(one)} → ${label(two)}`)
  }
  return differences
}

/** A motion value: how it is read off an entry, and the least tolerance it has, however small its range. */
const motionValues: readonly { name: string; read: (entry: MotionValues) => number | undefined; floor: number }[] = [
  { name: 'dx', read: (entry) => entry.dx, floor: motionFloor.px },
  { name: 'dy', read: (entry) => entry.dy, floor: motionFloor.px },
  { name: 'scale', read: (entry) => entry.scale, floor: motionFloor.scale },
  { name: 'width', read: (entry) => entry.box?.width, floor: motionFloor.px },
  { name: 'height', read: (entry) => entry.box?.height, floor: motionFloor.px },
  { name: 'rotate', read: (entry) => entry.rotate, floor: motionFloor.degrees },
]

/*
 * Rule 6: the same samples, and at each, the same things drawn with the same values: opacity within 0.02, each other
 * value within 1% of its range over the web's samples of that thing (with a floor for rounding; the size it settles
 * at may be 0.25 px off, and its way there is compared from it), and the same colours where both give them. A thing is a node by its index or a part by its name. Where the web passes the value
 * it settles at (a spring's overshoot, often under 1% of the range), native must pass it too, on the same side.
 */
const compareMotion = (web: Motion | null, native: Motion | null, nodes: readonly CaseNode[]): string[] => {
  if (!web && !native) return []
  if (!web) return ["native has motion.json and the web hasn't"]
  if (!native) return ['motion.json is missing on native']
  const differences: string[] = []
  if (web.trigger !== native.trigger) differences.push(`the trigger is ${web.trigger} on the web and ${native.trigger} on native`)
  const label = (entry: MotionKey) => {
    if (entry.index === undefined) return `part "${entry.part}"`
    const node = nodes[entry.index]
    return node ? `${named(node)} [${entry.index}]` : `[${entry.index}]`
  }
  const ranges = new Map<string, number>()
  for (const { name, read } of motionValues) {
    const seen = new Map<string, number[]>()
    for (const sample of web.samples) {
      for (const entry of sample.nodes) {
        const value = read(entry)
        if (value !== undefined) seen.set(motionKey(entry), [...(seen.get(motionKey(entry)) ?? []), value])
      }
    }
    for (const [key, values] of seen) ranges.set(`${key} ${name}`, Math.max(...values) - Math.min(...values))
  }
  const value = (number: number) => `${Math.round(number * 1000) / 1000}`
  // Each thing's values where it starts and where it settles: its first and last samples, on each side.
  const ends = (motion: Motion) => {
    const found = new Map<string, { first: number; last: number }>()
    for (const sample of motion.samples) {
      for (const entry of sample.nodes) {
        for (const { name, read } of motionValues) {
          const one = read(entry)
          if (one === undefined || name === 'rotate') continue
          const key = `${motionKey(entry)} ${name}`
          found.set(key, { first: found.get(key)?.first ?? one, last: one })
        }
      }
    }
    return found
  }
  const webEnds = ends(web)
  const nativeEnds = ends(native)
  for (const sample of web.samples) {
    const other = native.samples.find((one) => one.t === sample.t)
    if (!other) {
      differences.push(`native has no sample at ${sample.t} ms`)
      continue
    }
    const theirs = new Map(other.nodes.map((entry) => [motionKey(entry), entry]))
    for (const entry of sample.nodes) {
      const key = motionKey(entry)
      const twin = theirs.get(key)
      theirs.delete(key)
      if (!twin) {
        differences.push(`at ${sample.t} ms, ${label(entry)} is drawn on the web and not on native`)
        continue
      }
      const off: string[] = []
      if (Math.abs(entry.opacity - twin.opacity) > opacitySlack + rounding / 10) {
        off.push(`opacity ${value(entry.opacity)} → ${value(twin.opacity)} (±${opacitySlack})`)
      }
      for (const { name, read, floor } of motionValues) {
        const one = read(entry)
        const two = read(twin)
        if (one === undefined || two === undefined) continue
        const slack = Math.max(motionShare * (ranges.get(`${key} ${name}`) ?? 0), floor)
        const ours = webEnds.get(`${key} ${name}`)
        const theirs = nativeEnds.get(`${key} ${name}`)
        // A turn is the same a whole turn on: -179° and 181° are a degree from 180°.
        const apart = name === 'rotate' ? Math.abs(((one - two + 540) % 360) - 180) : Math.abs(one - two)
        const rests = ours && theirs && (name === 'width' || name === 'height') ? theirs.last - ours.last : 0
        const sameWay = Math.abs(rests) <= motionRest + rounding && Math.abs(two - one - rests) <= slack
        // Values the slack apart to the digit are within it: their difference carries a float's own error.
        if (apart > slack + 1e-9 && !sameWay) off.push(`${name} ${value(one)} → ${value(two)} (±${value(slack)})`)
        if (name === 'rotate' || !ours || !theirs || web.settled === false) continue
        const past = one - ours.last
        if ((ours.first - ours.last) * past < 0 && Math.abs(past) > floor) {
          const theirsPast = two - theirs.last
          if (!(theirsPast * past > 0 && Math.abs(theirsPast) > floor)) {
            off.push(`${name} passes where it settles by ${value(past)} on the web, and by ${value(theirsPast)} on native`)
          }
        }
      }
      for (const name of ['color', 'background'] as const) {
        const one = entry[name]
        const two = twin[name]
        if (one && two && !sameColour(one, two)) off.push(`${name} ${one} → ${two}`)
      }
      if (off.length > 0) differences.push(`at ${sample.t} ms, ${label(entry)}: ${off.join(', ')}`)
    }
    for (const entry of theirs.values()) differences.push(`at ${sample.t} ms, native draws ${label(entry)}, which the web doesn't`)
  }
  const extra = native.samples.filter((sample) => !web.samples.some((one) => one.t === sample.t)).map((sample) => `${sample.t}`)
  if (extra.length > 0) differences.push(`native has samples the web hasn't, at ${extra.join(', ')} ms`)
  return differences
}

/* ---- A case ----------------------------------------------------------------------------------------------------- */

type Result = 'pass' | 'fail' | 'accepted' | 'web error' | 'native error'

interface Failure {
  readonly rule: Rule | 'error'
  readonly differences: readonly string[]
  readonly accepted: boolean
}

interface Outcome {
  readonly key: string
  readonly result: Result
  readonly failures: readonly Failure[]
  readonly side: string | null
}

const compareCase = (key: string, webFolder: string, nativeFolder: string): Outcome => {
  const firstLine = (folder: string) => (readFileSync(join(folder, 'error.txt'), 'utf8').split('\n')[0] ?? '').slice(0, 200)
  if (existsSync(join(webFolder, 'error.txt'))) {
    return { key, result: 'web error', failures: [{ rule: 'error', differences: [firstLine(webFolder)], accepted: false }], side: null }
  }
  if (existsSync(join(nativeFolder, 'error.txt'))) {
    return {
      key,
      result: 'native error',
      failures: [{ rule: 'error', differences: [firstLine(nativeFolder)], accepted: false }],
      side: null,
    }
  }
  const web = readJson<Case>(join(webFolder, 'case.json'))!
  const native = readJson<Case>(join(nativeFolder, 'case.json'))!
  const accepted = acceptances.filter((entry) => glob(entry.case).test(key))
  const found = new Map<Rule, string[]>(rules.map((rule) => [rule, []]))
  const say = (rule: Rule, ...differences: string[]) => found.get(rule)?.push(...differences)

  const webNodes = normalise(web.nodes)
  const layers = byLayer(webNodes, normalise(native.nodes))
  say('tree', ...compareTrees(layers))

  const rootOff = edgesOff(web.root, native.root, rootSlack)
  if (rootOff.length > 0) say('boxes', `root: ${rootOff.join(', ')}`)
  for (const layer of layers) {
    for (const [i, j] of layer.pairs) {
      const off = edgesOff(layer.web[i]!.box, layer.native[j]!.box, nodeSlack)
      if (off.length > 0) say('boxes', `${named(layer.web[i]!)} [${layer.webAt[i]}]: ${off.join(', ')}`)
    }
  }

  const texts = matchTexts(readingOrder(web.texts), readingOrder(native.texts))
  for (const pair of texts.pairs) {
    // A cut a grapheme apart ends a glyph apart: its right edge isn't held.
    const edges = pair.cut && pair.web.text !== pair.native.text ? ['left', 'top', 'bottom'] : undefined
    const off = edgesOff(pair.web.box, pair.native.box, textSlack, edges)
    if (off.length > 0) say('boxes', `"${pair.web.text}": ${off.join(', ')}`)
    if (pair.web.color && pair.native.color && !sameColour(pair.web.color, pair.native.color)) {
      say('texts', `"${pair.web.text}" is ${pair.web.color} on the web and ${pair.native.color} on native`)
    }
  }
  say(
    'texts',
    ...texts.missing.map((line) => `"${line.text}" ${where(line.box)} isn't on native`),
    ...texts.extra.map((line) => `native paints "${line.text}" ${where(line.box)}, which the web doesn't`),
  )

  let pixels: Pixels | null = null
  const webShot = join(webFolder, 'shot.png')
  const nativeShot = join(nativeFolder, 'shot.png')
  if (!existsSync(nativeShot)) say('pixels', 'native wrote no shot.png')
  else if (existsSync(webShot)) {
    pixels = comparePixels(web, native, webShot, nativeShot, accepted)
    say('pixels', ...pixels.differences)
  }

  say('focus', ...compareFocus(web.focus, native.focus, webNodes))
  say(
    'motion',
    ...compareMotion(readJson<Motion>(join(webFolder, 'motion.json')), readJson<Motion>(join(nativeFolder, 'motion.json')), webNodes),
  )
  // Where the web's own play stops at the same step, Chromium can't do what it asks either, and both are compared there.
  const played = native.play
  if (played?.failed && played.failed.step !== web.play?.failed?.step)
    say('play', `native's play stopped at step ${played.failed.step}: ${played.failed.why}`)
  if (played?.diverged) say('play', `the pixels' window went another way than the tree's: ${played.diverged}`)

  const failures = rules
    .filter((rule) => (found.get(rule)?.length ?? 0) > 0)
    .map((rule) => {
      const differences = found.get(rule) ?? []
      const left = differences.filter((difference) => {
        const accepting = accepted.find((entry) => accepts(entry, rule, difference))
        if (accepting) used.add(accepting)
        return accepting === undefined
      })
      return { rule, differences: left.length > 0 ? left : differences, accepted: left.length === 0 }
    })
  const result: Result = failures.length === 0 ? 'pass' : failures.every((one) => one.accepted) ? 'accepted' : 'fail'
  let side: string | null = null
  if (result !== 'pass' && pixels) {
    side = join(options.out, 'compare', key, 'side.png')
    mkdirSync(join(side, '..'), { recursive: true })
    writeFileSync(side, encodePng(sideBySide(pixels.web, pixels.native, pixels.map, pixels.judged)))
  }
  return { key, result, failures, side }
}

/* ---- The run ---------------------------------------------------------------------------------------------------- */

const webCases = casesOf(options.web)
const nativeCases = casesOf(options.native)
const wanted = options.cases === undefined ? null : options.cases.split(',').map((one) => glob(one.trim()))
const keys = [...new Set([...webCases.keys(), ...nativeCases.keys()])]
  .filter((key) => !wanted || wanted.some((one) => one.test(key)))
  .toSorted()
if (keys.length === 0) fail(`there are no cases in ${relative(process.cwd(), options.web)} or ${relative(process.cwd(), options.native)}`)

rmSync(join(options.out, 'compare'), { recursive: true, force: true })
const outcomes: Outcome[] = []
const onlyWeb: string[] = []
const onlyNative: string[] = []
for (const key of keys) {
  const webFolder = webCases.get(key)
  const nativeFolder = nativeCases.get(key)
  if (!webFolder) onlyNative.push(key)
  else if (!nativeFolder) onlyWeb.push(key)
  else outcomes.push(compareCase(key, webFolder, nativeFolder))
}

const count = (result: Result) => outcomes.filter((one) => one.result === result).length
const escape = (text: string) => text.replaceAll('|', '\\|').replaceAll('\n', ' ')
const said = (failure: Failure) => {
  const first = failure.differences.slice(0, shown).map(escape).join('; ')
  const more = failure.differences.length > shown ? `; and ${failure.differences.length - shown} more` : ''
  return `**${failure.rule}**${failure.accepted ? ' (accepted)' : ''}: ${first}${more}`
}
const unused = acceptances.filter((entry) => !used.has(entry))
const tally =
  `${outcomes.length} cases compared: ${count('pass')} pass, ${count('fail')} fail, ${count('accepted')} accepted, ` +
  `${count('native error')} native errors, ${count('web error')} web errors`
const report = [
  '# Conformance',
  '',
  `${tally}. ${onlyWeb.length} only on the web, ${onlyNative.length} only on native.`,
  '',
  '| Case | Result | What failed |',
  '|---|---|---|',
  ...outcomes.map((one) => {
    const name = one.side ? `[${one.key}](${relative(options.out, one.side)})` : one.key
    return `| ${name} | ${one.result} | ${one.failures.map(said).join('<br>')} |`
  }),
  ...(onlyWeb.length > 0 ? ['', `## Only on the web (${onlyWeb.length})`, '', ...onlyWeb.map((key) => `- ${key}`)] : []),
  ...(onlyNative.length > 0 ? ['', `## Only on native (${onlyNative.length})`, '', ...onlyNative.map((key) => `- ${key}`)] : []),
  ...(unused.length > 0
    ? [
        '',
        '## Accepted differences no case needed',
        '',
        'These can come off accepted.json:',
        '',
        ...unused.map((entry) => `- ${entry.case} (${entry.component}): ${entry.reason}`),
      ]
    : []),
  '',
].join('\n')
mkdirSync(options.out, { recursive: true })
writeFileSync(join(options.out, 'report.md'), report)

const failing = outcomes.filter((one) => one.result === 'fail' || one.result === 'native error')

// What the ledger reads (`bun run ledger`): each case's result, and each rule it failed, accepted or not.
writeFileSync(
  join(options.out, 'compare.json'),
  `${JSON.stringify(
    {
      cases: Object.fromEntries(
        outcomes.map((one) => [
          one.key,
          { result: one.result, failed: one.failures.map((failure) => ({ rule: failure.rule, accepted: failure.accepted })) },
        ]),
      ),
      onlyWeb,
      onlyNative,
    },
    null,
    1,
  )}\n`,
)

/** A case's component: its story's id before `--`, Storybook's title. */
const componentOf = (key: string) => key.split('--')[0] ?? key
const clip = (text: string, length: number) => (text.length > length ? `${text.slice(0, length - 1)}…` : text)
const byComponent = new Map<string, Outcome[]>()
for (const one of outcomes) byComponent.set(componentOf(one.key), [...(byComponent.get(componentOf(one.key)) ?? []), one])
const lines = options.full
  ? failing.flatMap((one) => [
      `${one.result}: ${one.key}`,
      ...one.failures
        .filter((failure) => !failure.accepted)
        .flatMap((failure) => failure.differences.map((difference) => `    ${failure.rule}: ${difference}`)),
    ])
  : [
      ...[...byComponent].map(([component, all]) => {
        const passing = all.filter((one) => one.result === 'pass' || one.result === 'accepted').length
        return `  ${component}: ${passing}/${all.length}`
      }),
      ...failing.map((one) => {
        const first = one.failures.find((failure) => !failure.accepted)
        const rest = one.failures.filter((failure) => !failure.accepted).length - 1
        const why = first ? `${first.rule}${rest > 0 ? ` (+${rest})` : ''}: ${first.differences[0] ?? ''}` : ''
        return clip(`  ✗ ${one.key} ${why.replaceAll('\n', ' ')}`, 200)
      }),
    ]
process.stdout.write(
  `${[
    `compare: ${tally}`,
    `  ${onlyWeb.length} only on the web, ${onlyNative.length} only on native; ${unused.length} accepted differences unused`,
    ...lines,
    `  report: ${relative(process.cwd(), join(options.out, 'report.md'))}${options.full ? '' : ' (--full prints every difference)'}`,
  ].join('\n')}\n`,
)
process.exit(failing.length > 0 ? 1 : 0)
