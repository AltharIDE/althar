/*
 * The golden file the native tokens are held to: every token the kit declares as Chromium computes it in each theme,
 * read as the kit's modules read it (a part only night sets, through its light look there), written to
 * apps/native/crates/tokens/tests/chromium.json. The crate's tests (tests/kit.rs) hold the generated tokens to it, to
 * the unit.
 *
 *   bun apps/native/scripts/tokensGolden.ts
 *
 * Beside each value it keeps what Electron makes of it: a colour painted over white and over black, read back from a
 * screenshot, and whether Chromium keeps it as a legacy colour (which decides how a change to it is drawn); each easing
 * as a transition runs it, sampled; the clamp at three widths; the tokens reduced motion changes; every token
 * EdgeSheet's `.ink` sets again and every part read inside it, where a part's light look follows what `.ink` set; and a
 * few changes between colours as transitions draw them. It keeps the hash of each stylesheet it read, so the tests
 * fail where one changed and this wasn't run again.
 *
 * It needs a Playwright with its Chromium installed: this package's, or one on NODE_PATH.
 */

import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { delimiter, join, resolve } from 'node:path'
import type { BrowserType, Page } from 'playwright'

import { facts, fnv, plainCss } from './tokens.ts'

const root = resolve(import.meta.dir, '../../..')
const output = join(root, 'apps/native/crates/tokens/tests/chromium.json')
const inkFile = 'packages/ui/src/home/EdgeSheet/EdgeSheet.module.css'

/** Stops, saying why. */
const fail = (why: string): never => {
  console.error(`tokensGolden: ${why}`)
  process.exit(1)
}

// The widths a clamp is read at: below its floor, between, and past its ceiling.
const WIDTHS = [320, 1000, 2000]
// Where a change between two colours is read, of a linear transition.
const ALONG = [0.25, 0.5, 0.75]
// How many samples of an easing, at 0, 1/100, … 99/100 of a transition's time.
const SAMPLES = 100

// Changes between colours, as a transition draws them: two legacy colours, opaque and translucent, a legacy colour and
// one color-mix() made, two of those, and a part whose light look is `transparent`. Each pair differs in both themes.
const CHANGES: ReadonlyArray<readonly [string, string]> = [
  ['--n-1', '--n-4'],
  ['--line', '--line-3'],
  ['--signal-fill', '--hover-paper'],
  ['--n-4', '--signal-raised'],
  ['--hover-paper', '--pressed-paper'],
  ['--frost', '--paper'],
  ['--frost', '--hover-paper'],
  ['--logo-edge', '--signal-fill'],
]

/* ---- Reading what Chromium computes ----------------------------------------------------------------------------- */

const round = (value: number) => Math.round(value * 1e7) / 1e7 || 0

/** Splits at commas or space outside parentheses. */
const splitTop = (text: string, at: ',' | ' ') => {
  const parts: string[] = []
  let depth = 0
  let from = 0
  for (let i = 0; i < text.length; i++) {
    const char = text[i]
    if (char === '(') depth++
    else if (char === ')') depth--
    else if (depth === 0 && (at === ',' ? char === ',' : /\s/.test(char ?? ''))) {
      parts.push(text.slice(from, i).trim())
      from = i + 1
    }
  }
  parts.push(text.slice(from).trim())
  return parts.filter((part) => part !== '')
}

const toGamma = (c: number) => (Math.abs(c) <= 0.0031308 ? 12.92 * c : Math.sign(c) * (1.055 * Math.abs(c) ** (1 / 2.4) - 0.055))

// Oklab to sRGB as Björn Ottosson gives it, as the crate and the kit's own tests convert.
const fromOklab = (L: number, A: number, B: number) => {
  const l = (L + 0.3963377774 * A + 0.2158037573 * B) ** 3
  const m = (L - 0.1055613458 * A - 0.0638541728 * B) ** 3
  const s = (L - 0.0894841775 * A - 1.291485548 * B) ** 3
  return [
    toGamma(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
    toGamma(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
    toGamma(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s),
  ]
}

interface Colour {
  readonly text: string
  /** In sRGB, each channel 0 to 1 and clipped there, as it is painted. */
  readonly rgba: readonly number[]
  /** Kept as a legacy colour (hex, `rgb()`, `rgba()`): a change between two is drawn in sRGB, else in Oklab. */
  readonly legacy: boolean
}

const numbers = (text: string) =>
  text
    .split(/[\s,/]+/)
    .filter(Boolean)
    .map((word) => (word === 'none' ? 0 : Number(word)))

/**
 * A colour as Chromium serialises it. A legacy colour keeps its alpha in a byte, which Chromium paints with, and
 * prints the fewest places that come back to that byte: 0.067 is 17/255.
 */
const colour = (text: string): Colour => {
  const args = /^(rgba?|color|oklab)\((.*)\)$/.exec(text)
  if (args === null) return fail(`no colour here reads ${text}`)
  const [, fn, inside = ''] = args
  const [main = '', alphaText] = fn === 'rgb' || fn === 'rgba' ? [inside] : inside.split('/')
  let channels: number[]
  let alpha: number | undefined
  if (fn === 'rgb' || fn === 'rgba') {
    const [r = NaN, g = NaN, b = NaN, a] = numbers(main)
    channels = [r / 255, g / 255, b / 255]
    alpha = a === undefined ? 1 : Math.round(a * 255) / 255
  } else if (fn === 'color') {
    const [space, ...rgb] = main.trim().split(/\s+/)
    if (space !== 'srgb') return fail(`a colour in ${space}: ${text}`)
    channels = numbers(rgb.join(' '))
  } else {
    const [L = NaN, A = NaN, B = NaN] = numbers(main)
    channels = fromOklab(L, A, B)
  }
  alpha ??= alphaText === undefined ? 1 : Number(alphaText)
  const rgba = [...channels, alpha]
  if (rgba.length !== 4 || rgba.some((value) => !Number.isFinite(value))) return fail(`can't read ${text}`)
  return { text, rgba: rgba.map((value) => round(Math.min(1, Math.max(0, value)))), legacy: fn === 'rgb' || fn === 'rgba' }
}

const px = (text: string) => {
  const found = /^(-?[\d.e+-]+)px$/.exec(text)
  return found === null ? fail(`not a length in px: ${text}`) : Number(found[1])
}

const shadow = (text: string) => {
  const words = splitTop(text, ' ')
  const inset = words.includes('inset')
  const rest = words.filter((word) => word !== 'inset')
  const colourAt = rest.findIndex((word) => !word.endsWith('px'))
  const [x = NaN, y = NaN, blur = 0, spread = 0] = rest.filter((_, i) => i !== colourAt).map(px)
  return { x, y, blur, spread, inset, colour: colour(rest[colourAt] ?? fail(`a shadow with no colour: ${text}`)) }
}

const filter = (text: string) => {
  const found = /^([a-z-]+)\((.*)\)$/.exec(text)
  const [, fn, arg = ''] = found ?? fail(`not a filter: ${text}`)
  if (fn === 'blur') return { blur: px(arg) }
  if (fn === 'saturate') return { saturate: Number(arg) }
  if (fn === 'opacity') return { opacity: Number(arg) }
  if (fn === 'drop-shadow') return { dropShadow: shadow(arg) }
  return fail(`a filter the crate has no kind for: ${text}`)
}

/** A gradient's angle and stops, each stop with no position placed as CSS places it: the ends at 0 and 1, between them evenly. */
const gradient = (text: string) => {
  const found = /^linear-gradient\((.*)\)$/.exec(text)
  const parts = splitTop((found ?? fail(`not a linear gradient: ${text}`))[1] ?? '', ',')
  const first = parts[0] ?? ''
  const angle = first.endsWith('deg') ? Number(first.slice(0, -3)) : first.startsWith('to ') ? fail(`a side, not an angle: ${text}`) : 180
  const written = (first.endsWith('deg') ? parts.slice(1) : parts).map((stop) => {
    const [ink = '', at, ...more] = splitTop(stop, ' ')
    if (more.length > 0) return fail(`a stop with two positions: ${text}`)
    return { colour: colour(ink), at: at === undefined ? undefined : at.endsWith('%') ? Number(at.slice(0, -1)) / 100 : fail(text) }
  })
  const at = written.map((stop) => stop.at)
  at[0] ??= 0
  at[at.length - 1] ??= 1
  // A position before one already passed is moved up to it.
  let largest = 0
  at.forEach((value, i) => {
    if (value !== undefined) at[i] = largest = Math.max(largest, value)
  })
  for (let i = 1; i < at.length - 1; i++) {
    if (at[i] !== undefined) continue
    let next = i
    while (at[next] === undefined) next++
    const before = at[i - 1] ?? 0
    const after = at[next] ?? 1
    for (let j = i; j < next; j++) at[j] = before + ((after - before) * (j - i + 1)) / (next - i + 1)
  }
  return { angle, stops: written.map((stop, i) => ({ colour: stop.colour, at: round(at[i] ?? 0) })) }
}

const seconds = (text: string) => {
  const found = /^(-?[\d.e+-]+)(m?s)$/.exec(text)
  if (found === null) return fail(`not a time: ${text}`)
  return round(Number(found[1]) * (found[2] === 's' ? 1000 : 1))
}

// Registered properties for what has no property that keeps it whole: a number past a property's range, a percentage
// as itself. Each starts at a value no token has, so a reading Chromium couldn't make shows.
const REGISTERED = {
  Length: ['--golden-length', '<length>', '-12345px'],
  Percent: ['--golden-percent', '<percentage>', '-12345%'],
  Number: ['--golden-number', '<number>', '-12345'],
  Z: ['--golden-integer', '<integer>', '-12345'],
  Duration: ['--golden-time', '<time>', '-12345s'],
} as const
const registered = Object.values(REGISTERED)
  .map(([name, syntax, initial]) => `@property ${name} { syntax: '${syntax}'; inherits: false; initial-value: ${initial}; }`)
  .join('\n')
// What a colour inherits where its reading is one Chromium can't make.
const NO_COLOUR = 'rgb(1, 2, 3)'

/** The property that shows a kind's computed value, and what it is set to for a reading. */
const probe = (kind: string, reading: string): readonly [string, string] => {
  if (kind === 'Colour') return ['color', reading]
  if (kind === 'Channels') return ['color', `rgb(${reading})`]
  if (kind in REGISTERED) return [REGISTERED[kind as keyof typeof REGISTERED][0], reading]
  const property = {
    Easing: 'transition-timing-function',
    Fonts: 'font-family',
    Shadows: 'box-shadow',
    Clamp: 'padding-left',
    Filters: 'filter',
    Gradient: 'background-image',
  }[kind]
  return property === undefined ? fail(`no probe for a ${kind}`) : [property, reading]
}

/** What a kind's computed text says, as the golden file keeps it. */
const parse = (kind: string, text: string, name: string): Record<string, unknown> => {
  const sentinel =
    kind in REGISTERED ? REGISTERED[kind as keyof typeof REGISTERED][2] : kind === 'Colour' || kind === 'Channels' ? NO_COLOUR : undefined
  if (text === '' || text === sentinel) return fail(`Chromium can't read ${name} as a ${kind} (${text || 'nothing'})`)
  switch (kind) {
    case 'Colour':
    case 'Channels': {
      const { rgba, legacy } = colour(text)
      return { rgba, legacy }
    }
    case 'Length':
      return { value: px(text) }
    case 'Percent':
      return text.endsWith('%') ? { value: round(Number(text.slice(0, -1)) / 100) } : fail(`not a percentage: ${text}`)
    case 'Number':
    case 'Z':
      return { value: Number(text) }
    case 'Duration':
      return { value: seconds(text) }
    case 'Easing':
      return {}
    case 'Fonts':
      return { fonts: splitTop(text, ',').map((family) => family.replace(/^"(.*)"$/, '$1')) }
    case 'Shadows':
      return { shadows: text === 'none' ? [] : splitTop(text, ',').map(shadow) }
    case 'Clamp':
      return {}
    case 'Filters':
      return { filters: text === 'none' ? [] : splitTop(text, ' ').map(filter) }
    case 'Gradient':
      return gradient(text)
    default:
      return fail(`no kind ${kind}`)
  }
}

/* ---- The page ----------------------------------------------------------------------------------------------------- */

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

const [lightFile, darkFile, baseFile] = facts.sources.map(([file]) => file)
const read = (file: string) => readFileSync(join(root, file), 'utf8')
const css = [lightFile, darkFile, baseFile, inkFile].map((file) => read(file ?? fail('the generator names three stylesheets'))).join('\n')

interface Token {
  readonly name: string
  readonly kind: string
  readonly reading: string
}
const tokens: readonly Token[] = facts.tokens
const kindOf = (name: string) => tokens.find((token) => token.name === name)?.kind ?? fail(`${name} isn't a token`)

const open = async (page: Page, theme: string, body: string) => {
  const html = theme === 'dark' ? ' data-theme="dark"' : ''
  await page.setContent(
    `<!doctype html><html${html}><head><style>${css}\n${registered}</style></head><body style="margin:0;background:#808080">${body}</body></html>`,
  )
}

/** Each token's computed text, read on an element inside `#probe`. */
const computed = (page: Page, probes: readonly Token[]) =>
  page.evaluate(
    (probes) => {
      const host = document.getElementById('probe')!
      const out: Record<string, string> = {}
      for (const { name, property, value } of probes) {
        const el = document.createElement('div')
        el.style.setProperty(property, value)
        host.appendChild(el)
        out[name] = getComputedStyle(el).getPropertyValue(property).trim()
        el.remove()
      }
      return out
    },
    probes.map(({ name, kind, reading }) => {
      const [property, value] = probe(kind, reading)
      return { name, property, value }
    }),
  )

/** An easing as a transition of a second runs it: its progress at each hundredth. */
const sampled = (page: Page, reading: string) =>
  page.evaluate(
    ({ reading, samples }) => {
      const el = document.createElement('div')
      el.style.marginLeft = '0px'
      el.style.transition = 'margin-left 1000ms linear 0s'
      el.style.transitionTimingFunction = reading
      document.body.appendChild(el)
      // Its start is computed before it moves, so the change runs as a transition.
      getComputedStyle(el).getPropertyValue('margin-left')
      el.style.marginLeft = '1000px'
      const [transition] = el.getAnimations()
      if (transition === undefined) return null
      transition.pause()
      const out: number[] = []
      for (let i = 0; i < samples; i++) {
        transition.currentTime = (i * 1000) / samples
        out.push(transition.effect?.getComputedTiming().progress ?? NaN)
      }
      el.remove()
      return out
    },
    { reading, samples: SAMPLES },
  )

/** Each colour painted over white and over black, read back from a screenshot of the page. */
const painted = async (page: Page, theme: string, colours: readonly Token[]) => {
  const cell = (i: number, top: number, ground: string, { kind, reading }: Token) =>
    `<div style="position:absolute;left:${(i % 40) * 4}px;top:${top + Math.floor(i / 40) * 4}px;width:2px;height:2px;background:${ground}">` +
    `<div style="width:2px;height:2px;background-color:${kind === 'Channels' ? `rgb(${reading})` : reading}"></div></div>`
  await open(page, theme, colours.map((token, i) => cell(i, 0, 'white', token) + cell(i, 200, 'black', token)).join(''))
  const png = (await page.screenshot()).toString('base64')
  const pixels = await page.evaluate(
    async ({ png, count }) => {
      const image = new Image()
      image.src = `data:image/png;base64,${png}`
      await image.decode()
      const canvas = document.createElement('canvas')
      canvas.width = image.width
      canvas.height = image.height
      const context = canvas.getContext('2d')!
      context.drawImage(image, 0, 0)
      const at = (x: number, y: number) => [...context.getImageData(x, y, 1, 1).data].slice(0, 3)
      return Array.from({ length: count }, (_, i) => {
        const [x, y] = [(i % 40) * 4, Math.floor(i / 40) * 4]
        return { white: at(x, y), black: at(x, 200 + y) }
      })
    },
    { png, count: colours.length },
  )
  return new Map(colours.map((token, i) => [token.name, pixels[i] ?? fail(`no pixel for ${token.name}`)]))
}

/** A change from one colour to another as a linear transition of a second draws it, at each of `ALONG`. */
const change = (page: Page, from: string, to: string) =>
  page.evaluate(
    ({ from, to, along }) => {
      const el = document.createElement('div')
      el.style.transition = 'background-color 1000ms linear 0s'
      el.style.backgroundColor = from
      document.body.appendChild(el)
      getComputedStyle(el).getPropertyValue('background-color')
      el.style.backgroundColor = to
      const [transition] = el.getAnimations()
      if (transition === undefined) return null
      transition.pause()
      const out = along.map((t) => {
        transition.currentTime = t * 1000
        return getComputedStyle(el).backgroundColor
      })
      el.remove()
      return out
    },
    { from, to, along: ALONG },
  )

/* ---- What `.ink` sets ------------------------------------------------------------------------------------------- */

const inkRule = /(?:^|\}) ?\.ink \{([^}]*)\}/.exec(plainCss(read(inkFile)))?.[1] ?? fail(`${inkFile} has no .ink rule`)
const inkSets = inkRule
  .split(';')
  .map((declaration) => declaration.trim())
  .filter((declaration) => declaration.startsWith('--'))
  .map((declaration) => {
    const colon = declaration.indexOf(':')
    const name = declaration.slice(0, colon).trim()
    kindOf(name)
    return { name, initial: declaration.slice(colon + 1).trim() === 'initial' }
  })

/* ---- Writing it --------------------------------------------------------------------------------------------------- */

const chromium = findChromium()
const browser = await chromium.launch()
const context = await browser.newContext({ viewport: { width: 1000, height: 600 }, deviceScaleFactor: 1, reducedMotion: 'no-preference' })
const page = await context.newPage()
const themes: Record<string, Record<string, unknown>> = {}
const ink: Record<string, Record<string, unknown>> = {}
const changes: Record<string, unknown[]> = {}
// Inside the kit's root, where base.css sets what reduced motion changes.
const probeHost = (inside: string) => `<div class="ch-root"><div ${inside}><div id="probe" style="color:${NO_COLOUR}"></div></div></div>`

try {
  for (const theme of ['light', 'dark']) {
    await open(page, theme, probeHost(''))
    const texts = await computed(page, tokens)
    const values: Record<string, Record<string, unknown>> = {}
    for (const { name, kind } of tokens) values[name] = { kind, text: texts[name] ?? '', ...parse(kind, texts[name] ?? '', name) }

    for (const { name, kind, reading } of tokens) {
      if (kind === 'Easing') {
        const samples = (await sampled(page, reading)) ?? fail(`${name} runs no transition`)
        values[name] = { ...values[name], samples: samples.map(round) }
      }
      if (kind === 'Clamp') {
        const at: number[][] = []
        for (const width of WIDTHS) {
          await page.setViewportSize({ width, height: 600 })
          at.push([width, px((await computed(page, [{ name, kind, reading }]))[name] ?? '')])
        }
        await page.setViewportSize({ width: 1000, height: 600 })
        values[name] = { ...values[name], at }
      }
    }

    const drawn: unknown[] = []
    for (const [from, to] of CHANGES) {
      const reading = (name: string) => tokens.find((token) => token.name === name)?.reading ?? fail(`${name} isn't a token`)
      const along = (await change(page, reading(from), reading(to))) ?? fail(`${from} and ${to} are the same ${theme}: nothing changes`)
      drawn.push({ from, to, at: along.map((text, i) => ({ t: ALONG[i], ...colour(text) })) })
    }
    changes[theme] = drawn

    const colours = tokens.filter(({ kind }) => kind === 'Colour' || kind === 'Channels')
    for (const [name, ground] of await painted(page, theme, colours)) values[name] = { ...values[name], ...ground }
    themes[theme] = values

    await open(page, theme, probeHost('class="ink"'))
    const inside = tokens.filter(
      ({ name }) => facts.tokens.find((token) => token.name === name)?.part || inkSets.some((set) => set.name === name && !set.initial),
    )
    const inkTexts = await computed(page, inside)
    ink[theme] = Object.fromEntries(
      inside.map(({ name, kind }) => [name, { kind, text: inkTexts[name] ?? '', ...parse(kind, inkTexts[name] ?? '', name) }]),
    )
  }

  await context.close()
  const reduced = await browser.newContext({ viewport: { width: 1000, height: 600 }, reducedMotion: 'reduce' })
  const reducedPage = await reduced.newPage()
  await open(reducedPage, 'light', probeHost(''))
  const reducedTokens = facts.reduced.map((name) => ({ name, kind: kindOf(name), reading: `var(${name})` }))
  const reducedTexts = await computed(reducedPage, reducedTokens)
  const reducedValues = Object.fromEntries(
    reducedTokens.map(({ name, kind }) => [name, { kind, text: reducedTexts[name] ?? '', ...parse(kind, reducedTexts[name] ?? '', name) }]),
  )

  const sources = Object.fromEntries([...facts.sources, [inkFile, fnv(plainCss(read(inkFile)))]])
  const object = (entries: Record<string, unknown>, indent: string) =>
    `{\n${Object.entries(entries)
      .map(([key, value]) => `${indent}  ${JSON.stringify(key)}: ${JSON.stringify(value)}`)
      .join(',\n')}\n${indent}}`
  const list = (items: readonly unknown[], indent: string) =>
    `[\n${items.map((item) => `${indent}  ${JSON.stringify(item)}`).join(',\n')}\n${indent}]`
  const text = `{
  "chromium": ${JSON.stringify(browser.version())},
  "sources": ${JSON.stringify(sources)},
  "light": ${object(themes.light ?? {}, '  ')},
  "dark": ${object(themes.dark ?? {}, '  ')},
  "reduced": ${object(reducedValues, '  ')},
  "ink": {
    "initial": ${JSON.stringify(inkSets.filter((set) => set.initial).map((set) => set.name))},
    "declared": ${JSON.stringify(inkSets.filter((set) => !set.initial).map((set) => set.name))},
    "light": ${object(ink.light ?? {}, '    ')},
    "dark": ${object(ink.dark ?? {}, '    ')}
  },
  "changes": {
    "light": ${list(changes.light ?? [], '    ')},
    "dark": ${list(changes.dark ?? [], '    ')}
  }
}
`
  writeFileSync(output, text)
  process.stdout.write(
    `chromium.json: ${tokens.length} tokens in each theme from Chromium ${browser.version()}, ${facts.reduced.length} reduced, ${Object.keys(ink.light ?? {}).length} read inside .ink, ${CHANGES.length} changes\n`,
  )
} finally {
  await browser.close()
}
