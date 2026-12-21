/*
 * The golden file the native style system is held to: for a few stories of the kit, every element as Chromium has it
 * (its tag, its classes by module, the attributes and states its selectors read, its inline style) and what Chromium
 * computes for it, written to apps/native/crates/kit/tests/css/golden.json. The kit's tests (tests/css.rs) build the
 * same elements, resolve each from the compiled modules and hold what they get to it.
 *
 *   bun apps/native/scripts/cssGolden.ts
 *
 * It reads the kit's built Storybook (apps/native/conformance/out/storybook, which the web capture builds), and needs
 * a Playwright with its Chromium installed: this package's, or one on NODE_PATH.
 */

import { spawnSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { delimiter, join, relative, resolve, sep } from 'node:path'
import type { BrowserType } from 'playwright'

/** A line of what it did, on standard output. */
const say = (line: string) => process.stdout.write(`${line}\n`)

const root = resolve(import.meta.dir, '../../..')
const kit = join(root, 'packages/ui/src')
const staticDir = join(root, 'apps/native/conformance/out/storybook')
const output = join(root, 'apps/native/crates/kit/tests/css/golden.json')

/** The stories read, and in which themes: forced states, attributes, descendants, custom properties, a grid. */
const CASES: readonly (readonly [story: string, theme: string])[] = [
  ['primitives-button--all-states', 'light'],
  ['primitives-notice--shown', 'light'],
  ['primitives-switch--all-states', 'light'],
  ['primitives-switch--all-states', 'dark'],
  ['primitives-segmented--all-states', 'light'],
  ['primitives-kbd--all-states', 'light'],
  ['primitives-keyvalues--all-states', 'light'],
]

/** Stops, saying why. */
const fail = (why: string): never => {
  console.error(`cssGolden: ${why}`)
  process.exit(1)
}

if (!existsSync(join(staticDir, 'index.json'))) fail(`no built Storybook in ${relative(root, staticDir)}: run the web capture once`)

/* ---- Whose class a built class is ------------------------------------------------------------------------------- */

// The build names a class `local_hash`. Its module is the one named after the chunk of CSS that holds it
// (`Button-….css` is Button.module.css's), where that module has the class.
const modules = new Map<string, { path: string; classes: Set<string> }[]>()
const walk = (dir: string) => {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name)
    if (entry.isDirectory()) walk(path)
    else if (entry.name.endsWith('.module.css')) {
      const classes = new Set([...readFileSync(path, 'utf8').matchAll(/\.([A-Za-z_][\w-]*)/g)].map((found) => found[1]!))
      const name = entry.name.replace('.module.css', '')
      modules.set(name, [...(modules.get(name) ?? []), { path: relative(kit, path).split(sep).join('/'), classes }])
    }
  }
}
walk(kit)
const chunks = readdirSync(join(staticDir, 'assets'))
  .filter((name) => name.endsWith('.css'))
  .map((name) => ({ name: name.replace(/-[\w-]{8}\.css$/, ''), css: readFileSync(join(staticDir, 'assets', name), 'utf8') }))
const owners = new Map<string, string | null>()
/** The module of the built class `built`, a kit module's path under packages/ui/src; `null` for a class of the page's. */
const ownerOf = (built: string): string | null => {
  if (owners.has(built)) return owners.get(built)!
  const local = built.replace(/_[\w-]{5}$/, '')
  const found = new Set<string>()
  if (local !== built)
    for (const chunk of chunks) {
      if (!chunk.css.includes(`.${built}`)) continue
      for (const module of modules.get(chunk.name) ?? []) if (module.classes.has(local)) found.add(module.path)
    }
  if (found.size > 1) fail(`${built} could be a class of ${[...found].join(' or ')}`)
  const owner = found.size === 1 ? [...found][0]! : null
  owners.set(built, owner)
  return owner
}

/* ---- The page --------------------------------------------------------------------------------------------------- */

interface Seen {
  parent: number
  tag: string
  classes: string[]
  attrs: Record<string, string>
  states: string[]
  text: boolean
  style: [string, string][]
  computed: Record<string, unknown>
}

/** Every element under the story's `.ch-root`, parents first, as Chromium has it. */
const inPage = (): Seen[] => {
  const top = document.querySelector('#storybook-root .ch-root') ?? document.querySelector('.ch-root')
  if (!top) return []
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = 1
  const ink = canvas.getContext('2d', { willReadFrequently: true })!
  // A colour as sRGB bytes, however Chromium writes it.
  const colour = (value: string): number[] => {
    ink.clearRect(0, 0, 1, 1)
    ink.fillStyle = '#000'
    ink.fillStyle = value
    ink.fillRect(0, 0, 1, 1)
    return [...ink.getImageData(0, 0, 1, 1).data]
  }
  const px = (value: string) => (value.endsWith('px') ? Number.parseFloat(value) : null)
  // Commas outside brackets.
  const list = (value: string) => {
    const parts: string[] = []
    let depth = 0
    let from = 0
    for (let at = 0; at < value.length; at += 1) {
      if (value[at] === '(') depth += 1
      if (value[at] === ')') depth -= 1
      if (value[at] === ',' && depth === 0) {
        parts.push(value.slice(from, at).trim())
        from = at + 1
      }
    }
    parts.push(value.slice(from).trim())
    return parts
  }
  const shadows = (value: string) =>
    value === 'none'
      ? []
      : list(value).map((shadow) => {
          const inset = shadow.endsWith(' inset')
          const body = inset ? shadow.slice(0, -6) : shadow
          const close = body.lastIndexOf(')')
          const [paint, rest] =
            close < 0 ? [body.split(' ')[0]!, body.split(' ').slice(1).join(' ')] : [body.slice(0, close + 1), body.slice(close + 1)]
          const [x = 0, y = 0, blur = 0, spread = 0] = rest.trim().split(/\s+/).map(Number.parseFloat)
          return { colour: colour(paint), x, y, blur, spread, inset }
        })
  const forced = (element: Element, state: string) => {
    if (element.classList.contains(`pseudo-${state}`)) return true
    for (let above = element.parentElement; above; above = above.parentElement)
      if (above.classList.contains(`pseudo-${state}-all`)) return true
    return false
  }
  const seen: Seen[] = []
  const visit = (element: Element, parent: number) => {
    const style = getComputedStyle(element)
    const at = seen.length
    const attrs: Record<string, string> = {}
    for (const attr of element.attributes) if (/^(aria-|data-|role$|type$)/.test(attr.name)) attrs[attr.name] = attr.value
    const states = ['hover', 'active', 'focus', 'focus-visible', 'focus-within'].filter((state) => forced(element, state))
    if (element.matches(':disabled')) states.push('disabled')
    if (element.matches(':checked')) states.push('checked')
    // Its inline style as it is written: a shorthand whole, not the longhands it sets.
    const own = list((element.getAttribute('style') ?? '').replaceAll(';', ','))
      .map((declaration) => declaration.split(/:(.*)/s).map((part) => part.trim()))
      .filter((pair): pair is [string, string] => pair.length >= 2 && pair[0] !== '')
      .map(([name, value]): [string, string] => [name, value])
    // How much its transform scales it, whichever way it turns it.
    const [across = 1, up = 0] = style.transform === 'none' ? [] : style.transform.replace('matrix(', '').split(',').map(Number.parseFloat)
    const scale = Math.hypot(across, up)
    const [dx = '0px', dy = '0px'] = style.translate === 'none' ? [] : style.translate.split(' ')
    seen.push({
      parent,
      tag: element.localName,
      classes: [...element.classList].filter((name) => !name.startsWith('pseudo-')),
      attrs,
      states,
      text: [...element.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && (node.textContent ?? '').trim() !== ''),
      style: own,
      computed: {
        display: style.display,
        position: style.position,
        colour: colour(style.color),
        background: colour(style.backgroundColor),
        fontSize: px(style.fontSize),
        weight: Number.parseFloat(style.fontWeight),
        padding: [style.paddingTop, style.paddingRight, style.paddingBottom, style.paddingLeft].map(px),
        margin: [style.marginTop, style.marginRight, style.marginBottom, style.marginLeft].map(px),
        radius: [style.borderTopLeftRadius, style.borderTopRightRadius, style.borderBottomRightRadius, style.borderBottomLeftRadius].map(
          px,
        ),
        gap: [style.rowGap, style.columnGap].map(px),
        opacity: Number.parseFloat(style.opacity),
        shadows: shadows(style.boxShadow),
        outline: style.outlineStyle === 'none' ? 0 : px(style.outlineWidth),
        outlineOffset: px(style.outlineOffset),
        scale,
        translate: [px(dx), px(dy)],
      },
    })
    // What is under an icon is drawing, not elements a module styles.
    if (element.localName !== 'svg') for (const child of element.children) visit(child, at)
  }
  visit(top, -1)
  return seen
}

/* ---- The run ---------------------------------------------------------------------------------------------------- */

const findChromium = (): BrowserType => {
  const places = [
    join(root, 'apps/native/conformance/web'),
    import.meta.dir,
    ...(process.env.NODE_PATH ?? '').split(delimiter).filter(Boolean),
  ]
  for (const place of places) {
    try {
      const found = createRequire(join(place, 'noop.js'))('playwright') as typeof import('playwright')
      if (existsSync(found.chromium.executablePath())) return found.chromium
    } catch {
      // Not there; the next place may have one.
    }
  }
  return fail('no Playwright here has its Chromium installed')
}

const server = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  async fetch(request) {
    let path = decodeURIComponent(new URL(request.url).pathname)
    if (path.endsWith('/')) path += 'index.html'
    const local = resolve(staticDir, `.${path}`)
    if (local !== staticDir && !local.startsWith(staticDir + sep)) return new Response('Not found', { status: 404 })
    const file = Bun.file(local)
    return (await file.exists()) ? new Response(file) : new Response('Not found', { status: 404 })
  },
})

const viewport = { width: 1280, height: 800 }
const browser = await findChromium().launch()
const cases: unknown[] = []
try {
  const context = await browser.newContext({ viewport, deviceScaleFactor: 1 })
  for (const [story, theme] of CASES) {
    const page = await context.newPage()
    const globals = encodeURIComponent(`theme:${theme};a11y.manual:!true`)
    await page.goto(`http://127.0.0.1:${server.port}/iframe.html?id=${encodeURIComponent(story)}&viewMode=story&globals=${globals}`)
    await page.waitForSelector('#storybook-root .ch-root *')
    await page.evaluate(() => document.fonts.ready)
    // Past every transition a forced state starts as it lands.
    await page.waitForTimeout(1500)
    const seen = await page.evaluate(inPage)
    if (seen.length === 0) fail(`${story} drew nothing under .ch-root`)
    cases.push({
      story,
      theme,
      nodes: seen.map(({ classes, ...node }) => ({
        ...node,
        // Each class with its module; one of the page's own (a story's, the root's) with none.
        classes: classes.map((built) => {
          const owner = ownerOf(built)
          return owner === null ? ['', built] : [owner, built.replace(/_[\w-]{5}$/, '')]
        }),
      })),
    })
    await page.close()
    say(`cssGolden: ${story} (${theme}): ${seen.length} elements`)
  }
} finally {
  await browser.close()
  await server.stop(true)
}

writeFileSync(output, `${JSON.stringify({ viewport: [viewport.width, viewport.height], cases })}\n`)
// As the repository formats JSON, so the check of its formatting passes.
const formatted = spawnSync('bunx', ['vp', 'fmt', output], { cwd: join(root, 'apps/native'), stdio: 'inherit' })
if (formatted.status !== 0) fail('the golden file could not be formatted')
say(`cssGolden: wrote ${relative(root, output)}`)
