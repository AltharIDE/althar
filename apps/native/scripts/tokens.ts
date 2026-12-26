/*
 * The native app's design tokens, written from the kit's own: tokens.css (light), dark.css and base.css in
 * packages/ui/src/styles; the light look that each part only dark sets keeps as its fallback in the kit's modules,
 * `var(--part, its light look)`; and the springs of src/lib/motion/motion.ts, which tokens.css samples. It writes
 * apps/native/crates/tokens/src/generated.rs, and with `--check` writes nothing and fails where that file isn't what
 * it would write.
 *
 *   bun apps/native/scripts/tokens.ts [--check]
 *
 * Every custom property lands typed, or the script stops: it reads strictly, and stops on what it can't read rather
 * than guess or keep it as text: a value no kind here reads, a declaration it doesn't expect, a var() with nothing to
 * resolve to, a part with no light look or two. tokensGolden.ts writes what Chromium makes of the same tokens, which
 * the crate's tests hold it to.
 */

import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join, relative, resolve, sep } from 'node:path'

const root = resolve(import.meta.dir, '../../..')
const kit = join(root, 'packages/ui/src')
const styles = join(kit, 'styles')
const motionFile = join(kit, 'lib/motion/motion.ts')
const output = join(root, 'apps/native/crates/tokens/src/generated.rs')
const check = process.argv.includes('--check')

/** Stops, saying why: what this script can't read it doesn't guess at. */
const fail = (why: string): never => {
  console.error(`tokens: ${why}`)
  process.exit(1)
}

/* ---- Reading CSS ------------------------------------------------------------------------------------------------ */

interface Comment {
  readonly kind: 'comment'
  readonly text: string
  /** Written after a declaration, on its line: about that declaration alone. */
  readonly trailing: boolean
  readonly line: number
}

interface Declaration {
  readonly kind: 'declaration'
  readonly name: string
  readonly value: string
  readonly line: number
  /** A blank line before it. */
  readonly blank: boolean
}

interface Rule {
  readonly kind: 'rule'
  readonly prelude: string
  readonly items: readonly Item[]
  readonly line: number
}

type Item = Comment | Declaration | Rule

/** A stylesheet as its rules, declarations and comments, in order. */
const parseCss = (css: string, file: string): Item[] => {
  let at = 0
  let line = 1
  const stop = (why: string): never => fail(`${file}:${line}: ${why}`)
  const read = (inside: boolean): Item[] => {
    const items: Item[] = []
    let text = ''
    let start = line
    let blank = false
    // Newlines since the last item while nothing is being read: two make a blank line.
    let newlines = 0
    // The line the last declaration ended on, so a comment on it is that declaration's.
    let ended = -1
    let depth = 0
    const begin = () => {
      start = line
      blank = newlines >= 2
    }
    const endDeclaration = () => {
      const body = text.trim()
      text = ''
      if (body === '') return
      const colon = body.indexOf(':')
      if (colon <= 0) stop(`not a declaration: ${body}`)
      items.push({
        kind: 'declaration',
        name: body.slice(0, colon).trim(),
        value: body
          .slice(colon + 1)
          .replace(/\s+/g, ' ')
          .trim(),
        line: start,
        blank,
      })
      newlines = 0
      ended = line
    }
    while (at < css.length) {
      const c = css[at]!
      if (c === '/' && css[at + 1] === '*') {
        const end = css.indexOf('*/', at + 2)
        if (end === -1) stop('a comment that never closes')
        if (text.trim() !== '') stop('a comment inside a declaration')
        const body = css.slice(at + 2, end)
        items.push({ kind: 'comment', text: body, trailing: ended === line, line })
        newlines = 0
        ended = -1
        line += body.split('\n').length - 1
        at = end + 2
        continue
      }
      if (c === '"' || c === "'") {
        const end = css.indexOf(c, at + 1)
        if (end === -1 || css.slice(at, end).includes('\n')) stop('a string that never closes')
        if (text.trim() === '') begin()
        text += css.slice(at, end + 1)
        at = end + 1
        continue
      }
      at++
      if (c === '\n') {
        line++
        if (text.trim() === '') newlines++
        text += c
        continue
      }
      if (c === '(') depth++
      if (c === ')' && --depth < 0) stop('a ) with no (')
      if (depth === 0 && c === '{') {
        const prelude = text.trim().replace(/\s+/g, ' ')
        if (prelude === '') stop('a block with nothing before it')
        const from = start
        text = ''
        items.push({ kind: 'rule', prelude, items: read(true), line: from })
        newlines = 0
        ended = -1
        continue
      }
      if (depth === 0 && c === '}') {
        if (!inside) stop('a } with no {')
        endDeclaration()
        return items
      }
      if (depth === 0 && c === ';') {
        if (!inside) stop('a statement outside any rule')
        endDeclaration()
        continue
      }
      if (text.trim() === '' && !/\s/.test(c)) begin()
      text += c
    }
    if (inside) stop('a { that never closes')
    if (text.trim() !== '') stop(`text outside any rule: ${text.trim()}`)
    return items
  }
  return read(false)
}

/** The one rule a file holds, as `prelude`; its comments around it are left. */
const theRule = (items: readonly Item[], prelude: string, file: string): Rule => {
  const rules = items.filter((item): item is Rule => item.kind === 'rule')
  if (rules.length !== 1 || rules[0]!.prelude !== prelude)
    fail(`${file}: expected one ${prelude} block, found ${rules.map((rule) => rule.prelude).join(', ') || 'none'}`)
  return rules[0]!
}

/** A comment's words, each line trimmed and the empty ones at either end left out. */
const commentLines = (text: string): string[] => {
  const lines = text.split('\n').map((line) => line.trim())
  while (lines[0] === '') lines.shift()
  while (lines.at(-1) === '') lines.pop()
  return lines
}

/** A heading, `---- Surfaces ----`, read as `Surfaces`; anything else is not one. */
const headingOf = (comment: Comment): string | undefined => /^-{3,}\s*(.*?)\s*-*$/.exec(commentLines(comment.text)[0] ?? '')?.[1]

/* ---- Reading values ----------------------------------------------------------------------------------------------- */

/** Splits at what isn't inside parentheses: commas, or runs of space. */
const split = (text: string, at: 'comma' | 'space'): string[] => {
  const out: string[] = []
  let depth = 0
  let from = 0
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!
    if (c === '(') depth++
    if (c === ')') depth--
    const cut = depth === 0 && (at === 'comma' ? c === ',' : /\s/.test(c))
    if (cut) {
      out.push(text.slice(from, i).trim())
      from = i + 1
    }
  }
  out.push(text.slice(from).trim())
  return at === 'space' ? out.filter((part) => part !== '') : out
}

const NUMBER = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i

const number = (text: string): number | undefined => (NUMBER.test(text) ? Number(text) : undefined)

/** A number with this unit, or a bare 0 where `zero` allows one. */
const unit = (text: string, suffix: string, zero = false): number | undefined => {
  if (zero && text === '0') return 0
  return text.endsWith(suffix) ? number(text.slice(0, -suffix.length)) : undefined
}

const fn = (text: string, name: string): string | undefined =>
  text.startsWith(`${name}(`) && text.endsWith(')') ? text.slice(name.length + 1, -1).trim() : undefined

interface Rgba {
  readonly r: number
  readonly g: number
  readonly b: number
  readonly a: number
  /** Written as hex, rgb(), rgba() or transparent, CSS's legacy colours, which animate in sRGB between themselves. */
  readonly legacy: boolean
  /** The keyword `transparent`, which has no colour of its own to keep. */
  readonly clear?: boolean
}

/** An alpha as Chromium keeps a legacy colour's: in a byte. */
const byteAlpha = (alpha: number) => Math.round(alpha * 255) / 255

const toLinear = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)
const toGamma = (c: number) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055)
const unit01 = (c: number) => Math.min(1, Math.max(0, c))

// Oklab as Björn Ottosson gives it, as the kit's tests/tokens.test.ts converts, to within a unit of what Chromium
// paints.
const toOklab = ({ r, g, b }: Rgba): [number, number, number] => {
  const [lr, lg, lb] = [toLinear(r), toLinear(g), toLinear(b)]
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb)
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb)
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb)
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ]
}

const fromOklab = ([L, A, B]: readonly number[]): [number, number, number] => {
  const l = (L! + 0.3963377774 * A! + 0.2158037573 * B!) ** 3
  const m = (L! - 0.1055613458 * A! - 0.0638541728 * B!) ** 3
  const s = (L! - 0.0894841775 * A! - 1.291485548 * B!) ** 3
  return [
    unit01(toGamma(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s)),
    unit01(toGamma(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s)),
    unit01(toGamma(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s)),
  ]
}

/** One side of a color-mix(): a colour, and its share where it is given, before or after it. */
const mixSide = (text: string): { colour: Rgba; share: number | undefined } | undefined => {
  const words = split(text, 'space')
  const share = words.map((word) => unit(word, '%')).findIndex((value) => value !== undefined)
  if (share === -1) {
    const one = colour(text)
    return one === undefined ? undefined : { colour: one, share: undefined }
  }
  if (share !== 0 && share !== words.length - 1) return undefined
  const one = colour(words.filter((_, i) => i !== share).join(' '))
  return one === undefined ? undefined : { colour: one, share: unit(words[share]!, '%')! / 100 }
}

/**
 * A colour as Chromium reads it: hex, rgb() and rgba() with their alpha kept in a byte, transparent, and color-mix()
 * in srgb or oklab with premultiplied alpha, as CSS Color 5 has it, its result kept as it comes. Where a mix comes out
 * wholly transparent CSS leaves its channels undefined (Chromium gives black); here it keeps those of what had any
 * alpha, so a fade to it reads the same where a renderer interpolates colours unpremultiplied, as GPUI's gradients
 * do, and as tokens.css's own `--n-1-clear` is written for.
 */
const colour = (text: string): Rgba | undefined => {
  const value = text.trim()
  if (value === 'transparent') return { r: 0, g: 0, b: 0, a: 0, legacy: true, clear: true }
  const hex = /^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.exec(value)?.[1]
  if (hex !== undefined) {
    const full = hex.length <= 4 ? hex.replace(/./g, (c) => c + c) : hex
    const byte = (i: number) => Number.parseInt(full.slice(i * 2, i * 2 + 2), 16)
    return { r: byte(0) / 255, g: byte(1) / 255, b: byte(2) / 255, a: full.length === 8 ? byte(3) / 255 : 1, legacy: true }
  }
  const rgb = fn(value, 'rgba') ?? fn(value, 'rgb')
  if (rgb !== undefined) {
    const args = rgb.includes(',') ? split(rgb, 'comma') : rgb.split(/\s*\/\s*|\s+/)
    if (args.length < 3 || args.length > 4) return undefined
    const channels = args.slice(0, 3).map(number)
    const alpha = args[3] === undefined ? 1 : (number(args[3]) ?? (unit(args[3], '%') ?? Number.NaN) / 100)
    if (channels.some((c) => c === undefined || c < 0 || c > 255) || !(alpha >= 0 && alpha <= 1)) return undefined
    const [r, g, b] = channels as [number, number, number]
    return { r: r / 255, g: g / 255, b: b / 255, a: byteAlpha(alpha), legacy: true }
  }
  const mix = fn(value, 'color-mix')
  if (mix !== undefined) {
    const [space, first, second, ...more] = split(mix, 'comma')
    if (more.length > 0 || (space !== 'in srgb' && space !== 'in oklab') || first === undefined || second === undefined) return undefined
    const one = mixSide(first)
    const two = mixSide(second)
    if (one === undefined || two === undefined) return undefined
    const p1 = one.share ?? (two.share === undefined ? 0.5 : 1 - two.share)
    const p2 = two.share ?? 1 - p1
    const sum = p1 + p2
    if (!(sum > 0)) return undefined
    const [w1, w2] = [p1 / sum, p2 / sum]
    const alpha = one.colour.a * w1 + two.colour.a * w2
    // What each side brings: its share times its alpha, or where neither brings any, the colour of what has alpha.
    let [k1, k2] = [one.colour.a * w1, two.colour.a * w2]
    if (alpha === 0)
      [k1, k2] = one.colour.a > 0 && two.colour.a > 0 ? [w1 || 1, w2 || 1] : [one.colour.a > 0 ? 1 : 0, two.colour.a > 0 ? 1 : 0]
    const total = k1 + k2 || 1
    const blend = (x: readonly number[], y: readonly number[]) => x.map((v, i) => (v * k1 + y[i]! * k2) / total)
    const [r, g, b] =
      space === 'in oklab'
        ? fromOklab(blend(toOklab(one.colour), toOklab(two.colour)))
        : blend([one.colour.r, one.colour.g, one.colour.b], [two.colour.r, two.colour.g, two.colour.b])
    return { r: r!, g: g!, b: b!, a: alpha * Math.min(1, sum), legacy: false }
  }
  return undefined
}

interface Shadow {
  readonly x: number
  readonly y: number
  readonly blur: number
  readonly spread: number
  readonly colour: Rgba
  readonly inset: boolean
}

/** One shadow, `inset? x y blur? spread? colour`, the colour first or last; `lengths` how many lengths it may have. */
const shadow = (text: string, lengths: readonly [number, number], insetAllowed: boolean): Shadow | undefined => {
  const words = split(text, 'space')
  if (words.length === 0) return undefined
  const inset = words[0] === 'inset' || words.at(-1) === 'inset'
  if (inset && !insetAllowed) return undefined
  const rest = words.filter((word) => word !== 'inset')
  if (rest.length === 0 || rest.length !== words.length - (inset ? 1 : 0)) return undefined
  const ink = colour(rest[0]!) ?? colour(rest.at(-1)!)
  if (ink === undefined) return undefined
  const sizes = (colour(rest[0]!) === undefined ? rest.slice(0, -1) : rest.slice(1)).map((word) => unit(word, 'px', true))
  if (sizes.length < lengths[0] || sizes.length > lengths[1] || sizes.some((size) => size === undefined)) return undefined
  const [x, y, blur = 0, spread = 0] = sizes as number[]
  return { x: x!, y: y!, blur, spread, colour: ink, inset }
}

type Filter =
  | { readonly kind: 'Blur' | 'Saturate' | 'Opacity'; readonly amount: number }
  | { readonly kind: 'DropShadow'; readonly shadow: Shadow }

const filter = (text: string): Filter | undefined => {
  const blur = fn(text, 'blur')
  if (blur !== undefined) {
    const px = unit(blur, 'px', true)
    return px === undefined ? undefined : { kind: 'Blur', amount: px }
  }
  for (const kind of ['Saturate', 'Opacity'] as const) {
    const amount = fn(text, kind.toLowerCase())
    if (amount === undefined) continue
    const factor = number(amount) ?? (unit(amount, '%') === undefined ? undefined : unit(amount, '%')! / 100)
    return factor === undefined ? undefined : { kind, amount: factor }
  }
  const drop = fn(text, 'drop-shadow')
  const cast = drop === undefined ? undefined : shadow(drop, [2, 3], false)
  return cast === undefined ? undefined : { kind: 'DropShadow', shadow: cast }
}

interface Gradient {
  readonly angle: number
  readonly from: { readonly colour: Rgba; readonly at: number }
  readonly to: { readonly colour: Rgba; readonly at: number }
}

const SIDES: Record<string, number> = { 'to top': 0, 'to right': 90, 'to bottom': 180, 'to left': 270 }

/**
 * A `linear-gradient()` as its angle and its stops' texts, each colour unread and where it stands if it says. GPUI
 * draws two stops, so a gradient of more isn't one this script reads.
 */
const gradientParts = (text: string) => {
  const args = fn(text, 'linear-gradient')
  if (args === undefined) return undefined
  const parts = split(args, 'comma')
  const angle = unit(parts[0]!, 'deg') ?? SIDES[parts[0]!]
  const stops = (angle === undefined ? parts : parts.slice(1)).map((part) => {
    const [ink, at, ...more] = split(part, 'space')
    const where = at === undefined ? undefined : unit(at, '%')
    return ink === undefined || more.length > 0 || (at !== undefined && where === undefined) ? undefined : { ink, at: where }
  })
  if (stops.length !== 2 || stops.some((stop) => stop === undefined)) return undefined
  const [first, last] = stops as Array<{ ink: string; at: number | undefined }>
  // As CSS places stops: the first at 0 and the last at 1 where they don't say, and none before one ahead of it.
  const from = first!.at === undefined ? 0 : first!.at / 100
  const to = Math.max(from, last!.at === undefined ? 1 : last!.at / 100)
  return { angle: angle ?? 180, from: { ink: first!.ink, at: from }, to: { ink: last!.ink, at: to } }
}

const gradient = (text: string): Gradient | undefined => {
  const parts = gradientParts(text)
  const [from, to] = [colour(parts?.from.ink ?? ''), colour(parts?.to.ink ?? '')]
  if (parts === undefined || from === undefined || to === undefined) return undefined
  return { angle: parts.angle, from: { colour: from, at: parts.from.at }, to: { colour: to, at: parts.to.at } }
}

type Easing =
  | { readonly kind: 'cubic'; readonly points: readonly number[] }
  | { readonly kind: 'linear'; readonly points: ReadonlyArray<readonly [number, number]> }

const KEYWORD_CURVES: Record<string, readonly number[]> = {
  ease: [0.25, 0.1, 0.25, 1],
  'ease-in': [0.42, 0, 1, 1],
  'ease-out': [0, 0, 0.58, 1],
  'ease-in-out': [0.42, 0, 0.58, 1],
}

/**
 * A `linear()` as CSS Easing 2 reads it, into points of (input, output): a stop's one or two percentages are its
 * inputs; the first stop's input is 0 and the last's 1 where they are left out; an input less than one before it is
 * raised to it; and a run of stops with none is spaced evenly between those around it.
 */
const linear = (args: string): Array<[number, number]> | undefined => {
  const stops: Array<{ output: number; input: number | undefined }> = []
  for (const part of split(args, 'comma')) {
    const words = split(part, 'space')
    const outputs = words.map(number).filter((value) => value !== undefined)
    const inputs = words.map((word) => unit(word, '%'))
    if (outputs.length !== 1 || inputs.filter((value) => value !== undefined).length !== words.length - 1 || words.length > 3)
      return undefined
    const given = inputs.filter((value) => value !== undefined).map((value) => value / 100)
    if (given.length === 0) stops.push({ output: outputs[0]!, input: undefined })
    for (const input of given) stops.push({ output: outputs[0]!, input })
  }
  if (stops.length < 2) return undefined
  stops[0]!.input ??= 0
  stops.at(-1)!.input ??= 1
  let most = Number.NEGATIVE_INFINITY
  for (const stop of stops) {
    if (stop.input === undefined) continue
    stop.input = Math.max(stop.input, most)
    most = stop.input
  }
  for (let i = 0; i < stops.length; i++) {
    if (stops[i]!.input !== undefined) continue
    let next = i
    while (stops[next]!.input === undefined) next++
    const [from, to] = [stops[i - 1]!.input!, stops[next]!.input!]
    for (let j = i; j < next; j++) stops[j]!.input = from + ((to - from) * (j - i + 1)) / (next - i + 1)
  }
  return stops.map((stop) => [stop.input!, stop.output])
}

const easing = (text: string): Easing | undefined => {
  if (text === 'linear') return { kind: 'linear', points: linear('0, 1')! }
  const keyword = KEYWORD_CURVES[text]
  if (keyword !== undefined) return { kind: 'cubic', points: keyword }
  const cubic = fn(text, 'cubic-bezier')
  if (cubic !== undefined) {
    const points = split(cubic, 'comma').map(number)
    if (points.length !== 4 || points.some((p) => p === undefined)) return undefined
    const [x1, , x2] = points as number[]
    return x1! < 0 || x1! > 1 || x2! < 0 || x2! > 1 ? undefined : { kind: 'cubic', points: points as number[] }
  }
  const args = fn(text, 'linear')
  const points = args === undefined ? undefined : linear(args)
  return points === undefined ? undefined : { kind: 'linear', points }
}

// The reading of linear() is this script's own, so each run first holds it to how CSS Easing 2 reads a few.
for (const [text, want] of [
  ['0, 0.5, 1', '[[0,0],[0.5,0.5],[1,1]]'],
  ['0, 0.25 75%, 1', '[[0,0],[0.75,0.25],[1,1]]'],
  ['0, 0.3 50% 60%, 1', '[[0,0],[0.5,0.3],[0.6,0.3],[1,1]]'],
  ['0 20%, 0.5 10%, 1', '[[0.2,0],[0.2,0.5],[1,1]]'],
  ['0, 0.1, 0.4 50%, 0.9, 1', '[[0,0],[0.25,0.1],[0.5,0.4],[0.75,0.9],[1,1]]'],
]) {
  const got = JSON.stringify(linear(text!))
  if (got !== want) fail(`linear(${text}) reads as ${got}, not ${want}`)
}

const fonts = (text: string): string[] | undefined => {
  const families = split(text, 'comma').map((family) => {
    const quoted = /^(['"])(.+)\1$/.exec(family)?.[2]
    if (quoted !== undefined) return quoted
    return /^-?[A-Za-z_][\w-]*(?: [A-Za-z_][\w-]*)*$/.test(family) ? family : undefined
  })
  if (families.some((family) => family === undefined)) return undefined
  return families.length >= 2 || /^['"]/.test(text) ? (families as string[]) : undefined
}

/* ---- Kinds -------------------------------------------------------------------------------------------------------- */

/** How a kind of value is read from CSS and written as Rust. */
interface Kind<T> {
  /** As `Kind::…` names it. */
  readonly name: string
  readonly read: (text: string, token: string) => T | undefined
  /** Its type in Rust. */
  readonly type: string
  readonly literal: (value: T) => string
  /** The `Value` that holds it. */
  readonly value: string
}

const kind = <T>(spec: Kind<T>) => spec as unknown as Kind<unknown>

/** The shortest decimal that is the same f32, as Rust would print it; so a literal is never longer than it can be. */
const f32 = (x: number): string => {
  const value = Math.fround(x)
  if (value === 0) return '0.0'
  let text = String(value)
  for (let digits = 1; digits <= 9; digits++) {
    const shorter = Number(value.toPrecision(digits))
    if (Math.fround(shorter) === value) {
      text = String(shorter)
      break
    }
  }
  return /[.e]/.test(text) ? text : `${text}.0`
}

const hex = (c: Rgba) =>
  `0x${[c.r, c.g, c.b]
    .map((channel) =>
      Math.round(channel * 255)
        .toString(16)
        .padStart(2, '0'),
    )
    .join('')}`

/** Whether a channel is a whole byte, as hex and rgb() write one. */
const whole = (channel: number) => Math.abs(channel * 255 - Math.round(channel * 255)) < 1e-9

/** A legacy colour in bytes as hex, else as floats; a mix's as floats, as Chromium keeps it. */
const rgba = (c: Rgba): string => {
  if (!c.legacy) return `Rgba::mixed(${[c.r, c.g, c.b, c.a].map(f32).join(', ')})`
  if (![c.r, c.g, c.b, c.a].every(whole)) return `Rgba::new(${[c.r, c.g, c.b, c.a].map(f32).join(', ')})`
  if (c.a === 1) return `Rgba::hex(${hex(c)})`
  return `Rgba::hexa(${hex(c)}${Math.round(c.a * 255)
    .toString(16)
    .padStart(2, '0')})`
}

const shadowLiteral = (s: Shadow) =>
  `Shadow { x: ${f32(s.x)}, y: ${f32(s.y)}, blur: ${f32(s.blur)}, spread: ${f32(s.spread)}, colour: ${rgba(s.colour)}, inset: ${s.inset} }`

const f64 = (x: number) => (/[.e]/.test(String(x)) ? String(x) : `${x}.0`)

const string = (text: string) => JSON.stringify(text)

const gradientLiteral = (angle: number, [from, fromAt]: [string, number], [to, toAt]: [string, number]) =>
  `Gradient { angle: ${f32(angle)}, from: GradientStop { colour: ${from}, at: ${f32(fromAt)} }, to: GradientStop { colour: ${to}, at: ${f32(toAt)} } }`

const durationLiteral = (ms: number) =>
  Number.isInteger(ms) ? `Duration::from_millis(${ms})` : `Duration::from_nanos(${Math.round(ms * 1e6)})`

/** The kinds, tried in this order; the first that reads a token's every value is its kind. */
const KINDS: ReadonlyArray<Kind<unknown>> = [
  kind<number>({
    name: 'Z',
    read: (text, token) => (token.startsWith('--z-') && /^-?\d+$/.test(text) ? Number(text) : undefined),
    type: 'i32',
    literal: String,
    value: 'Z',
  }),
  kind<number>({
    name: 'Duration',
    read: (text) => unit(text, 'ms') ?? (unit(text, 's') === undefined ? undefined : unit(text, 's')! * 1000),
    type: 'Duration',
    literal: durationLiteral,
    value: 'Duration',
  }),
  kind<number>({ name: 'Length', read: (text) => unit(text, 'px'), type: 'f32', literal: f32, value: 'Length' }),
  kind<number>({
    name: 'Percent',
    read: (text) => (unit(text, '%') === undefined ? undefined : unit(text, '%')! / 100),
    type: 'f32',
    literal: f32,
    value: 'Percent',
  }),
  kind<number>({ name: 'Number', read: number, type: 'f32', literal: f32, value: 'Number' }),
  kind<Easing>({
    name: 'Easing',
    read: easing,
    type: 'Easing',
    literal: (e) =>
      e.kind === 'cubic'
        ? `Easing::CubicBezier(CubicBezier::new(${e.points.map(f32).join(', ')}))`
        : `Easing::Linear(&[${e.points.map(([input, output]) => `LinearPoint::new(${f32(input)}, ${f32(output)})`).join(', ')}])`,
    value: 'Easing',
  }),
  kind<readonly number[]>({
    name: 'Clamp',
    read: (text) => {
      const args = fn(text, 'clamp')
      const [min, vw, max, ...more] = args === undefined ? [] : split(args, 'comma')
      const values = [unit(min ?? '', 'px', true), unit(vw ?? '', 'vw'), unit(max ?? '', 'px', true)]
      return more.length > 0 || values.some((value) => value === undefined) ? undefined : (values as number[])
    },
    type: 'Clamp',
    literal: ([min, vw, max]) => `Clamp { min: ${f32(min!)}, vw: ${f32(vw!)}, max: ${f32(max!)} }`,
    value: 'Clamp',
  }),
  kind<Rgba>({ name: 'Colour', read: colour, type: 'Rgba', literal: rgba, value: 'Colour' }),
  kind<Rgba>({
    name: 'Channels',
    read: (text) => {
      const channels = split(text, 'comma').map(number)
      if (channels.length !== 3 || channels.some((c) => c === undefined || !Number.isInteger(c) || c < 0 || c > 255)) return undefined
      const [r, g, b] = channels as number[]
      return { r: r! / 255, g: g! / 255, b: b! / 255, a: 1, legacy: true }
    },
    type: 'Rgba',
    literal: rgba,
    value: 'Colour',
  }),
  kind<Shadow[]>({
    name: 'Shadows',
    read: (text) => {
      if (text === 'none') return []
      const shadows = split(text, 'comma').map((one) => shadow(one, [2, 4], true))
      return shadows.some((one) => one === undefined) ? undefined : (shadows as Shadow[])
    },
    type: "&'static [Shadow]",
    literal: (shadows) => `&[${shadows.map(shadowLiteral).join(', ')}]`,
    value: 'Shadows',
  }),
  kind<Filter[]>({
    name: 'Filters',
    read: (text) => {
      if (text === 'none') return []
      const filters = split(text, 'space').map(filter)
      return filters.some((one) => one === undefined) ? undefined : (filters as Filter[])
    },
    type: "&'static [Filter]",
    literal: (filters) =>
      `&[${filters.map((one) => (one.kind === 'DropShadow' ? `Filter::DropShadow(${shadowLiteral(one.shadow)})` : `Filter::${one.kind}(${f32(one.amount)})`)).join(', ')}]`,
    value: 'Filters',
  }),
  kind<Gradient>({
    name: 'Gradient',
    read: gradient,
    type: 'Gradient',
    literal: (g) => gradientLiteral(g.angle, [rgba(g.from.colour), g.from.at], [rgba(g.to.colour), g.to.at]),
    value: 'Gradient',
  }),
  kind<string[]>({
    name: 'Fonts',
    read: fonts,
    type: "&'static [&'static str]",
    literal: (families) => `&[${families.map(string).join(', ')}]`,
    value: 'Fonts',
  }),
]

/* ---- The tokens --------------------------------------------------------------------------------------------------- */

const lightFile = join(styles, 'tokens.css')
const darkFile = join(styles, 'dark.css')
const baseFile = join(styles, 'base.css')
/** A file's path from the repository's root, with `/` on every system, as the tests read it. */
const at = (file: string) => relative(root, file).split(sep).join('/')

/**
 * A stylesheet as the tests read it too: its comments left out and each run of space made one, so the same in any
 * layout and on any filesystem.
 */
export const plainCss = (css: string) =>
  css
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/[ \t\n\f\r]+/g, ' ')
    .trim()

/** FNV-1a, 64 bits, of a text's UTF-8, as sixteen hex digits: what the tests hash a stylesheet with. */
export const fnv = (text: string) => {
  let hash = 0xcbf29ce484222325n
  for (const byte of new TextEncoder().encode(text)) {
    hash ^= BigInt(byte)
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn
  }
  return hash.toString(16).padStart(16, '0')
}

/**
 * The kit's three stylesheets, plain, by their hash: written beside the tokens and in the golden file, so a change to
 * them that neither was written again from fails the crate's tests and not only `--check`.
 */
export const sources: ReadonlyArray<readonly [string, string]> = [lightFile, darkFile, baseFile].map(
  (file) => [at(file), fnv(plainCss(readFileSync(file, 'utf8')))] as const,
)

const lightCss = parseCss(readFileSync(lightFile, 'utf8'), at(lightFile))
const darkCss = parseCss(readFileSync(darkFile, 'utf8'), at(darkFile))
const baseCss = parseCss(readFileSync(baseFile, 'utf8'), at(baseFile))

const lightRule = theRule(lightCss, ':root', at(lightFile))
const darkRule = theRule(darkCss, ":root[data-theme='dark']", at(darkFile))

/** A token block's custom properties by name, and the scheme it names; anything else in it stops the script. */
const block = (rule: Rule, file: string) => {
  const found = new Map<string, Declaration>()
  let scheme: string | undefined
  for (const item of rule.items) {
    if (item.kind === 'rule') fail(`${file}:${item.line}: a rule inside the tokens' block`)
    if (item.kind !== 'declaration') continue
    if (item.name === 'color-scheme') {
      scheme = item.value
      continue
    }
    if (!item.name.startsWith('--'))
      fail(`${file}:${item.line}: ${item.name} isn't a custom property, and the native tokens don't carry it`)
    if (found.has(item.name)) fail(`${file}:${item.line}: ${item.name} is declared twice`)
    found.set(item.name, item)
  }
  if (scheme !== 'light' && scheme !== 'dark') fail(`${file}: its color-scheme is ${scheme ?? 'not set'}, neither light nor dark`)
  return { found, scheme: scheme as 'light' | 'dark' }
}

const light = block(lightRule, at(lightFile))
const dark = block(darkRule, at(darkFile))

/** Orders by UTF-16 code unit, which is the same in every locale, unlike localeCompare. */
const byCode = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0)

/** Every module of the kit, in one order on every filesystem, as the kit's own token test reads them. */
const modules = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true })
    .sort((a, b) => byCode(a.name, b.name))
    .flatMap((entry) =>
      entry.isDirectory() ? modules(join(dir, entry.name)) : entry.name.endsWith('.module.css') ? [join(dir, entry.name)] : [],
    )

const moduleCss = modules(kit).map((file) => ({
  module: relative(kit, file).split(sep).join('/'),
  css: plainCss(readFileSync(file, 'utf8')),
}))

/** Where the parenthesis that closes one opened just before `from` is. */
const closing = (text: string, from: number) => {
  let depth = 1
  let i = from
  for (; i < text.length && depth > 0; i++) {
    if (text[i] === '(') depth++
    if (text[i] === ')') depth--
  }
  if (depth !== 0) fail(`an unclosed parenthesis in ${text.slice(from - 4, from + 60)}`)
  return i - 1
}

/** A place the kit reads a part: the text there, in its module under packages/ui/src, and the light look it gives. */
interface Reading {
  readonly module: string
  readonly text: string
  readonly light?: string
}

/**
 * Where the kit's modules read a part: `var(--part, its light look)`, or `--alias: var(--part)`, a custom property of
 * a module's own that passes it on, whose own readers give the light look instead. A part read bare anywhere else
 * would have no light look, so that stops the script.
 */
const readingsOf = (name: string, through: readonly string[] = []): Reading[] => {
  const found: Reading[] = []
  const opening = `var(${name}`
  for (const { module, css } of moduleCss) {
    for (let i = css.indexOf(opening); i !== -1; i = css.indexOf(opening, i + 1)) {
      const after = css[i + opening.length]
      if (after === ',') {
        const end = closing(css, i + 4)
        found.push({ module, text: css.slice(i, end + 1), light: css.slice(i + opening.length + 1, end).trim() })
      } else if (after === ')') {
        const start = Math.max(css.lastIndexOf(';', i), css.lastIndexOf('{', i)) + 1
        const ends = [css.indexOf(';', i), css.indexOf('}', i)].filter((one) => one !== -1)
        const declaration = css.slice(start, Math.min(...ends)).trim()
        const alias = new RegExp(`^(--[\\w-]+): var\\(${name}\\)$`).exec(declaration)?.[1]
        if (alias === undefined) fail(`${module}: ${name} is read bare, \`${declaration}\`, with no light look beside it`)
        if (through.includes(alias!)) fail(`${[...through, name, alias].join(' → ')} goes round in a circle`)
        found.push({ module, text: declaration }, ...readingsOf(alias!, [...through, name]))
      }
    }
  }
  return found
}

/** The light look of each part only dark sets: what the kit reads it with, which must be one, and where it does. */
const parts = new Map<string, { readonly light: string; readonly readings: readonly Reading[] }>()
for (const name of dark.found.keys()) {
  if (light.found.has(name)) continue
  const readings = readingsOf(name)
  const looks = [...new Set(readings.flatMap((one) => (one.light === undefined ? [] : [one.light])))]
  if (looks.length !== 1)
    fail(
      `${name} is set only at night, so the kit's modules must read it with one light look beside it, var(${name}, …); found ${looks.length === 0 ? 'none' : looks.join(' | ')}`,
    )
  const unique = new Map(readings.map((one) => [`${one.module}\n${one.text}`, one]))
  const sorted = [...unique.values()].sort((a, b) => byCode(a.module, b.module) || byCode(a.text, b.text))
  parts.set(name, { light: looks[0]!, readings: sorted })
}

type Theme = 'light' | 'dark'

const environment = (theme: Theme): Map<string, string> => {
  const values = new Map([...light.found].map(([name, declaration]) => [name, declaration.value]))
  if (theme === 'light') for (const [name, part] of parts) values.set(name, part.light)
  else for (const [name, declaration] of dark.found) values.set(name, declaration.value)
  return values
}

const environments: Record<Theme, Map<string, string>> = { light: environment('light'), dark: environment('dark') }

/** The var() that `text` is, whole: its name, and its fallback where it has one. */
const wholeVar = (text: string) => {
  if (!text.startsWith('var(') || closing(text, 4) !== text.length - 1) return undefined
  const inside = text.slice(4, -1)
  const comma = inside.indexOf(',')
  return {
    name: (comma === -1 ? inside : inside.slice(0, comma)).trim(),
    fallback: comma === -1 ? undefined : inside.slice(comma + 1).trim(),
  }
}

/** `text` with each var() in it replaced by what it resolves to in a theme, its fallback where the theme has none. */
const expand = (text: string, theme: Theme, through: readonly string[] = []): string => {
  let out = ''
  let i = 0
  for (let found = text.indexOf('var(', i); found !== -1; found = text.indexOf('var(', i)) {
    out += text.slice(i, found)
    const end = closing(text, found + 4)
    const { name, fallback } = wholeVar(text.slice(found, end + 1))!
    if (through.includes(name)) fail(`${[...through, name].join(' → ')} goes round in a circle`)
    const value = environments[theme].get(name)
    if (value !== undefined) out += expand(value, theme, [...through, name])
    else if (fallback !== undefined) out += expand(fallback, theme, through)
    else fail(`var(${name}) has nothing to resolve to in the ${theme} theme${through.length > 0 ? `, through ${through.join(' → ')}` : ''}`)
    i = end + 1
  }
  return (out + text.slice(i)).replace(/\s+/g, ' ').trim()
}

interface Token {
  readonly name: string
  /** Set again at night, or resolving differently there: a field of Theme, or one of its parts. */
  readonly themed: boolean
  readonly part: boolean
  readonly kind: Kind<unknown>
  readonly light: unknown
  readonly dark: unknown
}

/** The kind that reads every one of a token's values; none, and the script stops, as no token is kept as text. */
const kindOf = (name: string, texts: readonly string[]) =>
  KINDS.find((one) => texts.every((text) => one.read(text, name) !== undefined)) ??
  fail(`${name} is \`${texts.join('` / `')}\`, which no kind here reads: teach this script to read it`)

/**
 * `transparent` has no colour of its own, so where a token is it in one theme and a colour in the other it keeps that
 * colour's channels at no alpha, as a mix to transparent keeps its colour: a fade between them then reads the same
 * where a renderer interpolates unpremultiplied.
 */
const keepChannels = (clear: Rgba, other: Rgba): Rgba =>
  clear.clear && other.a > 0 ? { ...other, a: 0, legacy: true, clear: true } : clear

/** The reduced-motion block's custom properties: `.ch-root`'s, inside base.css's `prefers-reduced-motion: reduce`. */
const REDUCED_MOTION = ['@media (prefers-reduced-motion: reduce)', '.ch-root']
const reduced = new Map<string, Declaration>()
let reducedComment: string[] = []
const walkBase = (items: readonly Item[], path: readonly string[]) => {
  items.forEach((item, i) => {
    if (item.kind === 'rule') {
      if (item.prelude === REDUCED_MOTION[0] && path.length === 0) {
        const before = items[i - 1]
        reducedComment = before?.kind === 'comment' && !before.trailing ? commentLines(before.text) : []
      }
      walkBase(item.items, [...path, item.prelude])
      return
    }
    if (item.kind !== 'declaration' || !item.name.startsWith('--')) return
    if (path.join(' > ') !== REDUCED_MOTION.join(' > '))
      fail(`${at(baseFile)}:${item.line}: ${item.name} is set in ${path.join(' > ') || 'no rule'}, which the native tokens don't read`)
    if (!light.found.has(item.name))
      fail(`${at(baseFile)}:${item.line}: ${item.name} is set for less motion but tokens.css has no such token`)
    if (reduced.has(item.name)) fail(`${at(baseFile)}:${item.line}: ${item.name} is set twice for less motion`)
    reduced.set(item.name, item)
  })
}
walkBase(baseCss, [])

const names = [...light.found.keys(), ...parts.keys()]
const tokens = new Map<string, Token>()
for (const name of names) {
  const texts = { light: expand(`var(${name})`, 'light'), dark: expand(`var(${name})`, 'dark') }
  const themed = dark.found.has(name) || texts.light !== texts.dark
  const reducedText = reduced.has(name) ? [expand(reduced.get(name)!.value, 'light')] : []
  const kind = kindOf(name, [texts.light, ...(themed ? [texts.dark] : []), ...reducedText])
  let [paper, night] = [kind.read(texts.light, name), kind.read(texts.dark, name)]
  if (kind.name === 'Colour') [paper, night] = [keepChannels(paper as Rgba, night as Rgba), keepChannels(night as Rgba, paper as Rgba)]
  tokens.set(name, { name, themed, part: parts.has(name), kind, light: paper, dark: night })
}

for (const [name, declaration] of reduced) {
  if (expand(declaration.value, 'light') !== expand(declaration.value, 'dark'))
    fail(`${at(baseFile)}:${declaration.line}: ${name} for less motion resolves differently by theme, which the native tokens don't carry`)
}

/* ---- base.css's root type and focus ring ------------------------------------------------------------------------- */

/** A top-level rule of base.css's declarations, by property. */
const baseRule = (prelude: string) => {
  const rule = baseCss.find((item): item is Rule => item.kind === 'rule' && item.prelude === prelude)
  if (rule === undefined) fail(`${at(baseFile)} has no ${prelude} rule`)
  return new Map(rule!.items.filter((item): item is Declaration => item.kind === 'declaration').map((item) => [item.name, item] as const))
}

const rootType = baseRule('.ch-root')
const focus = baseRule(':where(.ch-root) :where(:focus-visible)')

/** What `.ch-root` sets that is read here; and what is left, how a browser smooths and lays text, a native window's own. */
const ROOT_READ = new Set(['color', 'font-family', 'font-size', 'line-height', 'letter-spacing', 'font-feature-settings', 'overflow-wrap'])
const ROOT_LEFT = new Set(['-webkit-font-smoothing', '-moz-osx-font-smoothing', 'text-rendering'])
for (const [property, declaration] of rootType) {
  if (!ROOT_READ.has(property) && !ROOT_LEFT.has(property))
    fail(`${at(baseFile)}:${declaration.line}: .ch-root sets ${property}, which the native tokens don't carry yet: read it here`)
}

const rootValue = <T>(rule: Map<string, Declaration>, property: string, read: (text: string) => T | undefined, where: string): T => {
  const declaration = rule.get(property)
  const value = declaration === undefined ? undefined : read(declaration.value)
  if (value === undefined) fail(`${at(baseFile)}: ${where} ${property} is ${declaration?.value ?? 'not set'}, which this script can't read`)
  return value!
}

/** A var(--token) on its own: the token's name. */
const tokenName = (text: string) => {
  const name = /^var\((--[\w-]+)\)$/.exec(text)?.[1]
  return name !== undefined && tokens.has(name) ? name : undefined
}

// `root_type` breaks a word wider than its line, as `.ch-root` does: the kit says it by hand, for this value alone.
rootValue(rootType, 'overflow-wrap', (text) => (text === 'break-word' ? text : undefined), '.ch-root')

const kitRoot = {
  ink: rootValue(rootType, 'color', tokenName, '.ch-root'),
  font: rootValue(rootType, 'font-family', tokenName, '.ch-root'),
  size: rootValue(rootType, 'font-size', (text) => unit(text, 'px'), '.ch-root'),
  lineHeight: rootValue(rootType, 'line-height', number, '.ch-root'),
  letterSpacing: rootValue(rootType, 'letter-spacing', (text) => unit(text, 'em', true), '.ch-root'),
  features: rootValue(
    rootType,
    'font-feature-settings',
    (text) => {
      const features = split(text, 'comma').map((one) => /^'([a-z0-9]{4})' (\d+)$/.exec(one))
      return features.some((one) => one === null) ? undefined : features.map((one) => [one![1]!, Number(one![2])] as const)
    },
    '.ch-root',
  ),
  ring: rootValue(
    focus,
    'outline',
    (text) => {
      const [width, style, ink, ...more] = split(text, 'space')
      const px = unit(width ?? '', 'px')
      const name = tokenName(ink ?? '')
      return px === undefined || style !== 'solid' || name === undefined || more.length > 0 ? undefined : { width: px, ink: name }
    },
    ':focus-visible',
  ),
  ringOffset: rootValue(focus, 'outline-offset', (text) => unit(text, 'px', true), ':focus-visible'),
}

if (!tokens.get(kitRoot.ink)!.themed || tokens.get(kitRoot.ink)!.part || tokens.get(kitRoot.ink)!.kind.name !== 'Colour')
  fail(`.ch-root's colour ${kitRoot.ink} isn't a colour of the theme`)
if (!tokens.get(kitRoot.ring.ink)!.themed || tokens.get(kitRoot.ring.ink)!.part || tokens.get(kitRoot.ring.ink)!.kind.name !== 'Colour')
  fail(`the focus ring's ${kitRoot.ring.ink} isn't a colour of the theme`)
if (tokens.get(kitRoot.font)!.themed || tokens.get(kitRoot.font)!.kind.name !== 'Fonts')
  fail(`.ch-root's font ${kitRoot.font} isn't a font stack`)

/* ---- motion.ts's springs ------------------------------------------------------------------------------------------- */

const motionSource = readFileSync(motionFile, 'utf8')
const motionObject = /export const MOTION = \{([\s\S]*?)\n\} as const/.exec(motionSource)?.[1]
if (motionObject === undefined) fail(`${at(motionFile)}: no MOTION object to read the springs from`)
const springs = [...motionObject!.matchAll(/(?:\/\*\*((?:(?!\*\/)[\s\S])*)\*\/\s*)?(\w+): spring\(([\d.]+), ([\d.]+)\)/g)].map((match) => ({
  doc: match[1] === undefined ? [] : commentLines(match[1]).map((line) => line.replace(/^\*\s?/, '')),
  name: match[2]!,
  response: Number(match[3]),
  damping: Number(match[4]),
}))
const samples = Number(/springEasing\(response, damping, (\d+)\)/.exec(motionSource)?.[1])
if (springs.length === 0 || !Number.isInteger(samples)) fail(`${at(motionFile)}: no springs, or no count of points they are sampled at`)
for (const one of springs) {
  const curve = tokens.get(`--ease-${one.name}`)
  const time = tokens.get(`--${one.name}`)
  if (curve?.kind.name !== 'Easing' || (curve.light as Easing).kind !== 'linear' || time?.kind.name !== 'Duration')
    fail(`${at(motionFile)}: the ${one.name} spring has no --ease-${one.name} linear() and --${one.name} duration in tokens.css`)
}

/* ---- Writing Rust ------------------------------------------------------------------------------------------------- */

const KEYWORDS = new Set(
  'as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type unsafe use where while abstract become box do final macro override priv try typeof unsized virtual yield gen'.split(
    ' ',
  ),
)

const field = (name: string) => {
  const base = name.replace(/^--/, '').replace(/-/g, '_')
  if (!/^[a-z_][a-z0-9_]*$/.test(base)) fail(`${name} makes no Rust name`)
  return KEYWORDS.has(base) ? `r#${base}` : base
}

const constant = (name: string) => field(name).replace(/^r#/, '').toUpperCase()

/** A value as the doc says it: its CSS text, or where that is long, what it is. */
const shown = (text: string) => (text.length <= 90 ? `\`${text}\`` : `\`${text.slice(0, text.indexOf('(') + 1)}…)\``)

const docLines = (lines: readonly string[], indent: string) => lines.map((line) => `${indent}///${line === '' ? '' : ` ${line}`}`)

const trailingOf = (items: readonly Item[], name: string): string | undefined => {
  const i = items.findIndex((item) => item.kind === 'declaration' && item.name === name)
  const next = items[i + 1]
  return i !== -1 && next?.kind === 'comment' && next.trailing ? commentLines(next.text).join(' ') : undefined
}

/**
 * The comments of a block in the places they stand, for a stream of Rust that takes only some of its declarations:
 * before each declaration it takes, the heading over it and the comment over its run, each once.
 */
const commenter = (indent: string) => {
  let section: string[] | undefined
  let note: string[] | undefined
  const written = new Set<string[]>()
  return {
    read(comment: Comment) {
      if (comment.trailing) return
      const lines = commentLines(comment.text)
      const title = headingOf(comment)
      if (title !== undefined) {
        section = [`---- ${title} ----`, ...lines.slice(1)]
        note = undefined
      } else note = lines
    },
    before(out: string[]) {
      for (const lines of [section, note]) {
        if (lines === undefined || written.has(lines)) continue
        written.add(lines)
        if (lines === section && out.length > 0 && out.at(-1) !== '') out.push('')
        out.push(...lines.map((line) => `${indent}//${line === '' ? '' : ` ${line}`}`))
      }
    },
  }
}

/** The crate's types the generated code names, so it imports those and no more. */
const used = new Set<string>()
const TYPES = ['Rgba', 'Shadow', 'Filter', 'Gradient', 'GradientStop', 'Clamp', 'Easing', 'CubicBezier', 'LinearPoint', 'Duration']
const track = (text: string) => {
  for (const type of TYPES) if (new RegExp(`\\b${type}\\b`).test(text)) used.add(type)
  return text
}
const literal = (kind: Kind<unknown>, value: unknown) => {
  const text = kind.literal(value)
  track(`${text} ${kind.type}`)
  return text
}
const literalOf = (token: Token, theme: Theme) => literal(token.kind, theme === 'light' ? token.light : token.dark)

/** A constant's type: a constant is 'static already, so it isn't said. */
const constantType = (token: Token) => token.kind.type.replaceAll("&'static ", '&')

const COLOUR = KINDS.find((one) => one.name === 'Colour')!

/**
 * A part's light look as Rust that reads the theme it is in, so that where a sheet sets a token again, the part
 * follows it as the kit's `var(--part, var(--token))` does: a part read with one beside it is that part or else its
 * fallback; a token, its field or constant; a value, itself; a gradient, its stops so.
 */
const compile = (text: string, kind: Kind<unknown>, part: Token): string => {
  const whole = wholeVar(text)
  if (whole !== undefined) {
    if (parts.has(whole.name)) {
      if (whole.fallback === undefined) fail(`${part.name}'s light look reads ${whole.name} bare`)
      return `self.parts.${field(whole.name)}.unwrap_or(${compile(whole.fallback!, kind, part)})`
    }
    const token = tokens.get(whole.name) ?? fail(`${part.name}'s light look reads ${whole.name}, which is no token`)
    if (token.kind !== kind) fail(`${part.name} is a ${kind.name}, but its light look reads ${whole.name}, a ${token.kind.name}`)
    return token.themed ? `self.${field(whole.name)}` : constant(whole.name)
  }
  if (!text.includes('var(')) {
    const value = kind.read(text, part.name) ?? fail(`${part.name}'s light look, ${text}, isn't a ${kind.name}`)
    return literal(kind, kind === COLOUR ? keepChannels(value as Rgba, part.dark as Rgba) : value)
  }
  const stops = kind.name === 'Gradient' ? gradientParts(text) : undefined
  if (stops === undefined) return fail(`${part.name}'s light look, ${text}, reads tokens in a way this script can't write as Rust yet`)
  const ink = (one: string) => compile(one, COLOUR, part)
  return track(gradientLiteral(stops.angle, [ink(stops.from.ink), stops.from.at], [ink(stops.to.ink), stops.to.at]))
}

const out: string[] = []

/* The Theme struct: what differs between the themes in tokens.css's order with its comments, then the parts. */
const themed = names.filter((name) => tokens.get(name)!.themed && !parts.has(name))
const partNames = [...parts.keys()]

const fieldDoc = (token: Token): string[] => {
  const lines: string[] = []
  const lightNote = trailingOf(lightRule.items, token.name)
  const darkNote = trailingOf(darkRule.items, token.name)
  if (lightNote !== undefined) lines.push(lightNote)
  if (darkNote !== undefined) lines.push(lightNote === undefined ? darkNote : `At night: ${darkNote}`)
  if (lines.length > 0) lines.push('')
  const lightText = light.found.get(token.name)!.value
  const darkText = dark.found.get(token.name)?.value
  lines.push(
    darkText === undefined
      ? `\`${token.name}\`: ${shown(lightText)} in either theme, which resolves differently in each.`
      : `\`${token.name}\`: ${shown(lightText)} on paper, ${shown(darkText)} at night.`,
  )
  return lines
}

const partDoc = (token: Token): string[] => {
  const note = trailingOf(darkRule.items, token.name)
  const part = parts.get(token.name)!
  return [
    ...(note === undefined ? [] : [note, '']),
    `\`${token.name}\`: ${shown(dark.found.get(token.name)!.value)} at night; else its light look, ${shown(part.light)}, as`,
    `${[...new Set(part.readings.filter((one) => one.light !== undefined).map((one) => one.module))].join(', ')} read it.`,
  ]
}

const structLines: string[] = []
{
  const comments = commenter('    ')
  for (const item of lightRule.items) {
    if (item.kind === 'comment') comments.read(item)
    if (item.kind !== 'declaration' || !themed.includes(item.name)) continue
    comments.before(structLines)
    const token = tokens.get(item.name)!
    structLines.push(...docLines(fieldDoc(token), '    '), `    pub ${field(token.name)}: ${token.kind.type},`)
  }
}

/** The Parts struct, in dark.css's order with its comments. */
const partLines: string[] = []
{
  const comments = commenter('    ')
  for (const item of darkRule.items) {
    if (item.kind === 'comment') comments.read(item)
    if (item.kind !== 'declaration' || !parts.has(item.name)) continue
    comments.before(partLines)
    const token = tokens.get(item.name)!
    partLines.push(...docLines(partDoc(token), '    '), `    pub ${field(token.name)}: Option<${token.kind.type}>,`)
  }
}

/** One theme's values, in its own file's order with its comments, then what it doesn't set itself, then its parts. */
const themeValue = (theme: Theme) => {
  const scheme = theme === 'light' ? light.scheme : dark.scheme
  const lines: string[] = [`        scheme: Scheme::${scheme === 'light' ? 'Light' : 'Dark'},`]
  const rule = theme === 'light' ? lightRule : darkRule
  const comments = commenter('        ')
  const written = new Set<string>()
  for (const item of rule.items) {
    if (item.kind === 'comment') comments.read(item)
    if (item.kind !== 'declaration' || !themed.includes(item.name)) continue
    comments.before(lines)
    lines.push(`        ${field(item.name)}: ${literalOf(tokens.get(item.name)!, theme)},`)
    written.add(item.name)
  }
  const rest = themed.filter((name) => !written.has(name))
  if (rest.length > 0) {
    lines.push('', '        // Not set again at night: each follows another token, and so resolves to its value at night.')
    for (const name of rest) lines.push(`        ${field(name)}: ${literalOf(tokens.get(name)!, theme)},`)
  }
  if (theme === 'light')
    lines.push(
      '',
      '        // On paper no part is set: each is its light look (Theme::logo_tile and the rest).',
      '        parts: Parts::NONE,',
    )
  else {
    lines.push('', '        // ---- Parts that look different at night ----', '        parts: Parts {')
    for (const name of partNames) lines.push(`            ${field(name)}: Some(${literalOf(tokens.get(name)!, 'dark')}),`)
    lines.push('        },')
  }
  return lines
}

const lightValue = themeValue('light')
const darkValue = themeValue('dark')

/** What each theme's file says of it: the comment that opens tokens.css's block, and the one over dark.css's. */
const firstOf = (items: readonly Item[]) => (items[0]?.kind === 'comment' ? commentLines(items[0].text) : [])
const lightDoc = firstOf(lightRule.items)
const darkDoc = firstOf(darkCss)
if (lightDoc.length === 0 || darkDoc.length === 0) fail("tokens.css's block and dark.css each open with a comment saying what the theme is")

/* Each part's method: its night look where it is set, else its light look, read in the theme it is in. */
const resolverLines = partNames.flatMap((name) => {
  const token = tokens.get(name)!
  const part = parts.get(name)!
  return [
    '',
    ...docLines(partDoc(token), '    '),
    `    pub fn ${field(name)}(&self) -> ${token.kind.type} {`,
    `        self.parts.${field(name)}.unwrap_or(${compile(part.light, token.kind, token)})`,
    '    }',
  ]
})

/* The constants: what is the same in both themes, in tokens.css's order with its comments. */
const constantLines: string[] = []
{
  const comments = commenter('')
  for (const item of lightRule.items) {
    if (item.kind === 'comment') comments.read(item)
    if (item.kind !== 'declaration' || tokens.get(item.name)?.themed !== false) continue
    comments.before(constantLines)
    const token = tokens.get(item.name)!
    const note = trailingOf(lightRule.items, token.name)
    constantLines.push(
      ...docLines([...(note === undefined ? [] : [note, '']), `\`${token.name}\`: ${shown(item.value)}.`], ''),
      `pub const ${constant(token.name)}: ${constantType(token)} = ${literalOf(token, 'light')};`,
    )
  }
}

/* get(), set() and unset(): any token by its CSS name. */
const valueOf = (token: Token, from: string) => `Value::${token.kind.value}(${from})`
const getArms = names.map((name) => {
  const token = tokens.get(name)!
  const from = token.part ? `self.${field(name)}()` : token.themed ? `self.${field(name)}` : constant(name)
  return `            ${string(name)} => ${valueOf(token, from)},`
})
const setArms = [...themed, ...partNames].map((name) => {
  const token = tokens.get(name)!
  const to = token.part ? `self.parts.${field(name)} = Some(value)` : `self.${field(name)} = value`
  return `            (${string(name)}, Value::${token.kind.value}(value)) => ${to},`
})
const unsetArms = partNames.map((name) => `            ${string(name)} => self.parts.${field(name)} = None,`)

const reducedLines: string[] = []
for (const [name, declaration] of reduced) {
  const token = tokens.get(name)!
  reducedLines.push(
    ...docLines([`\`${name}\`: ${shown(declaration.value)}, where it is ${shown(light.found.get(name)!.value)} otherwise.`], '    '),
    `    pub const ${constant(name)}: ${constantType(token)} = ${literal(token.kind, token.kind.read(expand(declaration.value, 'light'), name))};`,
  )
}

/* Every declaration, where it came from and its kind. */
const declared: Array<{ name: string; source: string; kind: string }> = [
  ...[...light.found.keys()].map((name) => ({ name, source: 'Light', kind: tokens.get(name)!.kind.name })),
  ...[...dark.found.keys()].map((name) => ({ name, source: 'Dark', kind: tokens.get(name)!.kind.name })),
  ...[...reduced.keys()].map((name) => ({ name, source: 'ReducedMotion', kind: tokens.get(name)!.kind.name })),
]

const imports = ['Declared', 'Kind', 'Part', 'Scheme', 'Source', 'Value', ...[...used].filter((type) => type !== 'Duration')].sort(byCode)

out.push(
  "// @generated by apps/native/scripts/tokens.ts from the kit's tokens (packages/ui/src/styles: tokens.css,",
  '// dark.css and base.css), the light looks its modules read the parts only dark sets with, and its springs',
  "// (packages/ui/src/lib/motion/motion.ts). Don't edit it: change those, then run `bun apps/native/scripts/tokens.ts`.",
  '',
  ...(used.has('Duration') ? ['use std::time::Duration;', ''] : []),
  `use crate::{${imports.join(', ')}};`,
  '',
  '/// The tokens that differ between the themes: each that dark.css sets again (its colours and shadows), each that',
  '/// follows one that does, and the parts only night sets. Read one theme or the other whole, as the window takes the',
  '/// scheme the person chose; a sheet that sets tokens again for what it holds is a copy with those changed',
  '/// ([`Theme::set`], [`Theme::unset`]), and its parts follow them.',
  '#[derive(Clone, Copy, Debug, PartialEq)]',
  'pub struct Theme {',
  "    /// The theme's `color-scheme`, which the window's own controls follow.",
  '    pub scheme: Scheme,',
  ...structLines,
  '',
  '    /// The parts only night sets; read each through its method, which falls back to its light look.',
  '    pub parts: Parts,',
  '}',
  '',
  '/// The parts that look different at night (dark.css): set only there, and read through their methods on [`Theme`],',
  "/// which fall back to each one's light look as the kit's `var(--part, …)` does. `None` is a part not set, as on paper",
  '/// or where a sheet sets it back to `initial`.',
  '#[derive(Clone, Copy, Debug, PartialEq)]',
  'pub struct Parts {',
  ...partLines,
  '}',
  '',
  'impl Parts {',
  '    /// No part set, as on paper.',
  '    pub const NONE: Parts = Parts {',
  ...partNames.map((name) => `        ${field(name)}: None,`),
  '    };',
  '}',
  '',
  'static LIGHT: Theme = Theme::LIGHT;',
  'static DARK: Theme = Theme::DARK;',
  '',
  'impl Theme {',
  ...docLines(lightDoc, '    '),
  '    pub const LIGHT: Theme = Theme {',
  ...lightValue,
  '    };',
  '',
  ...docLines(darkDoc, '    '),
  '    pub const DARK: Theme = Theme {',
  ...darkValue,
  '    };',
  '',
  '    /// Paper, once for the whole app: a theme is a few kilobytes, so it is read where it is rather than copied.',
  "    pub fn light() -> &'static Theme {",
  '        &LIGHT',
  '    }',
  '',
  '    /// Night, once for the whole app.',
  "    pub fn dark() -> &'static Theme {",
  '        &DARK',
  '    }',
  '',
  '    /// The theme of a scheme.',
  "    pub fn of(scheme: Scheme) -> &'static Theme {",
  '        match scheme {',
  '            Scheme::Light => &LIGHT,',
  '            Scheme::Dark => &DARK,',
  '        }',
  '    }',
  ...resolverLines,
  '',
  '    /// The tokens that differ between the themes, and the parts of their own, by their CSS names.',
  "    pub const NAMES: &'static [&'static str] = &[",
  ...[...themed, ...partNames].map((name) => `        ${string(name)},`),
  '    ];',
  '',
  '    /// A token by its CSS name, `--n-0`, as it is in this theme, whether it differs between the themes or not; a part',
  '    /// as its method reads it.',
  '    pub fn get(&self, name: &str) -> Option<Value> {',
  '        Some(match name {',
  ...getArms,
  '            _ => return None,',
  '        })',
  '    }',
  '',
  '    /// Sets a token that differs between the themes again, by its CSS name, as a rule sets it for what it holds; what',
  '    /// follows it in this theme was resolved where the theme is, as in CSS, and stays. False where it is no such token,',
  '    /// or the value is of another kind.',
  '    pub fn set(&mut self, name: &str, value: Value) -> bool {',
  '        match (name, value) {',
  ...setArms,
  '            _ => return false,',
  '        }',
  '        true',
  '    }',
  '',
  '    /// Sets a part back to `initial`, so it reads as its light look. False where it is no part.',
  '    pub fn unset(&mut self, name: &str) -> bool {',
  '        match name {',
  ...unsetArms,
  '            _ => return false,',
  '        }',
  '        true',
  '    }',
  '}',
  '',
  ...constantLines,
  '',
  ...docLines(reducedComment, ''),
  '///',
  '/// The tokens that change for it are here; durations go to nothing, but for what an overlay does as it opens and',
  '/// shuts, which keeps `--enter` and `--exit` as a fade.',
  'pub mod reduced_motion {',
  '    use super::*;',
  '',
  ...reducedLines,
  '',
  '    /// A token that changes where the person asks for less motion, by its CSS name.',
  '    pub fn get(name: &str) -> Option<Value> {',
  '        Some(match name {',
  ...[...reduced.keys()].map((name) => `            ${string(name)} => ${valueOf(tokens.get(name)!, constant(name))},`),
  '            _ => return None,',
  '        })',
  '    }',
  '}',
  '',
  "/// The type every part inherits from the kit's root (`.ch-root` in base.css), and its one focus ring.",
  'pub mod root {',
  '    use super::*;',
  '',
  `    /// \`font-size: ${rootType.get('font-size')!.value}\`.`,
  `    pub const FONT_SIZE: f32 = ${f32(kitRoot.size)};`,
  `    /// \`line-height: ${rootType.get('line-height')!.value}\`, times the font's size.`,
  `    pub const LINE_HEIGHT: f32 = ${f32(kitRoot.lineHeight)};`,
  `    /// \`letter-spacing: ${rootType.get('letter-spacing')!.value}\`, in ems: times the font's size.`,
  `    pub const LETTER_SPACING: f32 = ${f32(kitRoot.letterSpacing)};`,
  `    /// \`font-feature-settings: ${rootType.get('font-feature-settings')!.value}\`: Inter's alternates, as OpenType tags and their values.`,
  `    pub const FONT_FEATURES: &[(&str, u32)] = &[${kitRoot.features.map(([tag, value]) => `(${string(tag)}, ${value})`).join(', ')}];`,
  `    /// \`font-family: var(${kitRoot.font})\`.`,
  `    pub const FONT: &[&str] = super::${constant(kitRoot.font)};`,
  '',
  `    /// \`color: var(${kitRoot.ink})\`: the words' ink.`,
  '    pub const fn ink(theme: &Theme) -> Rgba {',
  `        theme.${field(kitRoot.ink)}`,
  '    }',
  '',
  `    /// The focus ring, shown only for the keyboard: \`outline: ${focus.get('outline')!.value}\`, its width in px.`,
  `    pub const FOCUS_RING_WIDTH: f32 = ${f32(kitRoot.ring.width)};`,
  `    /// \`outline-offset: ${focus.get('outline-offset')!.value}\`: how far outside the part it is drawn.`,
  `    pub const FOCUS_RING_OFFSET: f32 = ${f32(kitRoot.ringOffset)};`,
  '',
  `    /// The focus ring's ink: \`var(${kitRoot.ring.ink})\`.`,
  '    pub const fn focus_ring(theme: &Theme) -> Rgba {',
  `        theme.${field(kitRoot.ring.ink)}`,
  '    }',
  '}',
  '',
  "/// The kit's springs (packages/ui/src/lib/motion/motion.ts), which tokens.css carries as `linear()` curves: what",
  '/// moves runs on those curves, never on the springs (`crate::motion`).',
  'pub mod springs {',
  '    use crate::motion::Spring;',
  '',
  ...springs.flatMap((one) => [
    ...docLines(one.doc, '    '),
    `    pub const ${one.name.toUpperCase()}: Spring = Spring::new(${f64(one.response)}, ${f64(one.damping)});`,
  ]),
  '',
  '    /// How many steps the kit samples a spring at for its `linear()`.',
  `    pub const POINTS: usize = ${samples};`,
  '',
  '    /// Each spring, with the tokens that carry it: its `linear()` and how long it runs.',
  '    pub const SAMPLED: &[(Spring, &str, &str)] = &[',
  ...springs.map((one) => `        (${one.name.toUpperCase()}, ${string(`--ease-${one.name}`)}, ${string(`--${one.name}`)}),`),
  '    ];',
  '}',
  '',
  '/// Every custom property the kit declares, in each block that declares it, with the kind it landed as.',
  'pub const DECLARED: &[Declared] = &[',
  ...declared.map((one) => `    Declared { name: ${string(one.name)}, source: Source::${one.source}, kind: Kind::${one.kind} },`),
  '];',
  '',
  '/// Each part only night sets, with its light look and where the kit reads it so.',
  'pub const PARTS: &[Part] = &[',
  ...partNames.map((name) => {
    const part = parts.get(name)!
    const read = part.readings.map((one) => `(${string(one.module)}, ${string(one.text)})`).join(', ')
    return `    Part { name: ${string(name)}, light: ${string(part.light)}, read: &[${read}] },`
  }),
  '];',
  '',
  "/// The kit's stylesheets this was written from, by the FNV-1a hash of each with its comments left out and its space",
  "/// made single: the tests hash the files as they are, so a change to them that this wasn't written again from fails.",
  'pub const SOURCES: &[(&str, u64)] = &[',
  ...sources.map(([file, hash]) => `    (${string(file)}, 0x${hash}),`),
  '];',
  '',
)

const generated = out.join('\n').replace(/\n{3,}/g, '\n\n')

/** What the golden file is made from: each token, its kind and how the kit reads it, and the stylesheets' hashes. */
export const facts = {
  tokens: names.map((name) => {
    const token = tokens.get(name)!
    const part = parts.get(name)
    return {
      name,
      kind: token.kind.name,
      themed: token.themed,
      part: part !== undefined,
      reading: part === undefined ? `var(${name})` : `var(${name}, ${part.light})`,
    }
  }),
  reduced: [...reduced.keys()],
  sources,
}

/* ---- The summary, and writing or checking ------------------------------------------------------------------------ */

if (import.meta.main) {
  const counts = new Map<string, { themed: number; same: number }>()
  for (const token of tokens.values()) {
    const count = counts.get(token.kind.name) ?? { themed: 0, same: 0 }
    if (token.themed) count.themed++
    else count.same++
    counts.set(token.kind.name, count)
  }
  const width = Math.max(...[...counts.keys()].map((name) => name.length))
  /** Says a line on standard output: what the script made, for the person who ran it. */
  const say = (line: string) => process.stdout.write(`${line}\n`)
  say(
    `${tokens.size} tokens from ${declared.length} declarations: tokens.css ${light.found.size}, dark.css ${dark.found.size}, base.css's reduced motion ${reduced.size}; every one typed`,
  )
  for (const [name, count] of [...counts].sort(([a, x], [b, y]) => y.themed + y.same - (x.themed + x.same) || byCode(a, b)))
    say(
      `  ${name.toLowerCase().padEnd(width)}  ${String(count.themed + count.same).padStart(3)}  (${count.themed} by theme, ${count.same} the same in both)`,
    )

  const current = existsSync(output) ? readFileSync(output, 'utf8') : undefined
  if (check) {
    if (current !== generated) {
      console.error(`${relative(root, output)} is stale: run bun apps/native/scripts/tokens.ts`)
      process.exit(1)
    }
    say(`${relative(root, output)} is up to date`)
  } else {
    if (current !== generated) writeFileSync(output, generated)
    say(`${current === generated ? 'unchanged' : 'wrote'} ${relative(root, output)}`)
  }
}
