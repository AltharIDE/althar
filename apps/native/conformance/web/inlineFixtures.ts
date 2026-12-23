/*
 * What Chromium makes of the inline fixtures the kit's inline formatting context is tested against
 * (crates/kit/tests/inline/fixtures.json): each fixture's HTML laid out in the kit's root type with the fonts the
 * storybook build loads, and the box of every piece of text on every line, of every inline element's fragments and of
 * every atomic box, from the block's top-left corner, and the block's width where it is a flex item. Written to
 * crates/kit/tests/inline/chromium.json, which `cargo test -p althar-kit inline` reads.
 *
 *   bun apps/native/conformance/web/inlineFixtures.ts [--static apps/native/conformance/out/storybook]
 */
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { delimiter, join, resolve } from 'node:path'

/** A length in pixels, or a keyword such as `middle`. */
type Valign = number | string
type Span = {
  mono?: boolean
  size?: number
  weight?: number
  line?: number
  lineNormal?: boolean
  pad?: number[]
  border?: number
  bg?: boolean
  radius?: number
  whiteSpace?: string
  wordBreak?: string
  tracking?: number
  clone?: boolean
  anywhere?: boolean
  valign?: Valign
}
type Node = string | { span: Span; items: Node[] } | { box: { w: number; h: number; valign?: Valign } } | { chip: string } | { br: true }
type Fixture = {
  name: string
  width: number
  align?: string
  whiteSpace?: string
  indent?: number
  overflowWrap?: string
  /** `text-wrap-style`: `balance` or `pretty`. */
  textWrap?: string
  /** `text-overflow: ellipsis` on a block that clips. */
  ellipsis?: boolean
  /** `-webkit-line-clamp` on a `-webkit-box` that clips. */
  clamp?: number
  /** `dir="auto"`, each paragraph by its own first letter. */
  dir?: boolean
  /** The block is a flex item in a row `width` wide: as wide as its words, shrunk no further than they let it be. */
  shrinks?: boolean
  items: Node[]
}

/** What a fixture's block sets beyond the kit's root type. */
const blockStyle = (fixture: Fixture) =>
  [
    fixture.dir ? 'unicode-bidi:plaintext' : '',
    fixture.textWrap ? `text-wrap-style:${fixture.textWrap}` : '',
    fixture.ellipsis ? 'overflow:hidden;text-overflow:ellipsis' : '',
    fixture.clamp ? `display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:${fixture.clamp};overflow:hidden` : '',
  ]
    .filter(Boolean)
    .map((css) => `;${css}`)
    .join('')

const here = import.meta.dir
const tests = resolve(here, '../../crates/kit/tests/inline')
const flag = process.argv.indexOf('--static')
const built = resolve(flag > 0 ? process.argv[flag + 1]! : join(here, '../out/storybook'))
const sheet = readdirSync(join(built, 'assets')).find(
  (file) => file.endsWith('.css') && readFileSync(join(built, 'assets', file), 'utf8').includes('Inter Variable'),
)
if (!sheet) throw new Error(`${built} has no stylesheet with the kit's fonts: build the storybook first`)

const escape = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;')
const valign = (value: Valign | undefined) =>
  value === undefined ? '' : `vertical-align:${typeof value === 'number' ? `${value}px` : value};`
const html = (node: Node): string => {
  if (typeof node === 'string') return escape(node)
  if ('br' in node) return '<br>'
  if ('chip' in node)
    return `<span data-box style="display:inline-flex;font:400 11px/14px 'JetBrains Mono Variable';padding:1px 5px;border:1px solid #888">${escape(node.chip)}</span>`
  if ('box' in node) {
    const { w, h } = node.box
    return `<span data-box style="display:inline-block;width:${w}px;height:${h}px;background:#ccc;${valign(node.box.valign)}"></span>`
  }
  const s = node.span
  const css = [
    s.mono ? "font-family:'JetBrains Mono Variable'" : '',
    s.size ? `font-size:${s.size}px` : '',
    s.weight ? `font-weight:${s.weight}` : '',
    s.line ? `line-height:${s.line}px` : '',
    s.lineNormal ? 'line-height:normal' : '',
    s.pad ? `padding:${s.pad.map((side) => `${side}px`).join(' ')}` : '',
    s.border ? `border:${s.border}px solid #888` : '',
    s.bg ? 'background:#ddd' : '',
    s.radius ? `border-radius:${s.radius}px` : '',
    s.whiteSpace ? `white-space:${s.whiteSpace}` : '',
    s.wordBreak ? `word-break:${s.wordBreak}` : '',
    s.tracking !== undefined ? `letter-spacing:${s.tracking}px` : '',
    s.clone ? 'box-decoration-break:clone;-webkit-box-decoration-break:clone' : '',
    s.anywhere ? 'overflow-wrap:anywhere' : '',
    valign(s.valign).replace(/;$/, ''),
  ].filter(Boolean)
  return `<span data-span style="${css.join(';')}">${node.items.map(html).join('')}</span>`
}

const fixtures = JSON.parse(readFileSync(join(tests, 'fixtures.json'), 'utf8')) as Fixture[]
const page_html = `<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="assets/${sheet}">
<body style="margin:0;background:#fff">${fixtures
  .map(
    (fixture) =>
      `${fixture.shrinks ? `<div style="display:flex;width:${fixture.width}px">` : ''}<div class="fixture" style="${fixture.shrinks ? '' : `width:${fixture.width}px;`}margin:0 0 20px 0;color:#141417;font-family:'Inter Variable';font-size:13px;line-height:1.45;letter-spacing:-0.005em;font-feature-settings:'cv05' 1,'cv11' 1,'ss03' 1;text-rendering:optimizeLegibility;text-align:${fixture.align ?? (fixture.dir ? 'start' : 'left')};white-space:${fixture.whiteSpace ?? 'normal'};text-indent:${fixture.indent ?? 0}px;overflow-wrap:${fixture.overflowWrap ?? 'normal'}${blockStyle(fixture)}"${fixture.dir ? ' dir="auto"' : ''}>${fixture.items.map(html).join('')}</div>${fixture.shrinks ? '</div>' : ''}`,
  )
  .join('\n')}</body>`
writeFileSync(join(built, 'inline-fixtures.html'), page_html)

const findChromium = () => {
  for (const place of [here, ...(process.env.NODE_PATH ?? '').split(delimiter).filter(Boolean)]) {
    try {
      const found = createRequire(join(place, 'noop.js'))('playwright') as typeof import('playwright')
      if (existsSync(found.chromium.executablePath())) return found.chromium
    } catch {
      // Not there; the next place may have one.
    }
  }
  throw new Error('no Playwright here has its Chromium installed')
}

const server = Bun.serve({ port: 0, fetch: (request) => new Response(Bun.file(join(built, new URL(request.url).pathname))) })
const browser = await findChromium().launch()
const page = await browser.newPage({ viewport: { width: 900, height: 900 } })
await page.goto(`http://localhost:${server.port}/inline-fixtures.html`)
const read = await page.evaluate(async () => {
  for (const font of [
    "400 13px 'Inter Variable'",
    "550 13px 'Inter Variable'",
    "600 13px 'Inter Variable'",
    "400 11px 'JetBrains Mono Variable'",
  ])
    await document.fonts.load(font, 'Aa’')
  await document.fonts.ready
  const round = (value: number) => Math.round(value * 100) / 100
  return [...document.querySelectorAll('.fixture')].map((block) => {
    const origin = block.getBoundingClientRect()
    const rects: { kind: string; x: number; y: number; w: number; h: number }[] = []
    const add = (kind: string, rect: DOMRect) => {
      if (rect.width > 0 || kind !== 'text')
        rects.push({
          kind,
          x: round(rect.left - origin.left),
          y: round(rect.top - origin.top),
          w: round(rect.width),
          h: round(rect.height),
        })
    }
    const walk = (node: globalThis.Node) => {
      if (node.nodeType === 3) {
        const range = document.createRange()
        range.selectNodeContents(node)
        for (const rect of range.getClientRects()) add('text', rect)
        return
      }
      const element = node as HTMLElement
      if (element.hasAttribute('data-box')) return add('box', element.getBoundingClientRect())
      if (element.hasAttribute('data-span')) for (const rect of element.getClientRects()) add('span', rect)
      for (const child of element.childNodes) walk(child)
    }
    for (const child of block.childNodes) walk(child)
    // A flex item's width is its own: what its words let it shrink to.
    const width = block.parentElement === document.body ? {} : { width: round(origin.width) }
    return { height: round(origin.height), ...width, rects }
  })
})

/*
 * Where Chromium breaks a line between two ASCII characters, which it reads from a table of its own rather than
 * from UAX #14 (text_break_iterator.cc: no break after "/", one before "(", one after "?"): asked of it pair by
 * pair, each in a block too narrow for anything, after a letter (a "-" before a digit breaks only after a letter or
 * a digit, which the kit's code says itself). Once as `word-break: normal` and once as `break-all`.
 */
const pairs = await page.evaluate(() => {
  const tables: Record<string, string[]> = {}
  for (const mode of ['normal', 'break-all']) {
    const host = document.createElement('div')
    host.style.cssText = `width:0;font:13px 'Inter Variable';word-break:${mode}`
    const blocks: Text[] = []
    for (let first = 0x21; first <= 0x7e; first++)
      for (let second = 0x21; second <= 0x7e; second++) {
        const block = document.createElement('div')
        const text = document.createTextNode(`a${String.fromCharCode(first, second)}a`)
        block.append(text)
        host.append(block)
        blocks.push(text)
      }
    document.body.append(host)
    const range = document.createRange()
    const top = (text: Text, at: number) => {
      range.setStart(text, at)
      range.setEnd(text, at + 1)
      return range.getBoundingClientRect().top
    }
    const rows: string[] = []
    for (let first = 0; first < 94; first++) {
      let row = 0n
      for (let second = 0; second < 94; second++) {
        const text = blocks[first * 94 + second]!
        if (top(text, 2) > top(text, 1) + 1) row |= 1n << BigInt(second)
      }
      rows.push(`0x${row.toString(16)}`)
    }
    host.remove()
    tables[mode] = rows
  }
  return tables
})
const table = (name: string, doc: string, rows: string[]) =>
  `/// ${doc}\npub(super) const ${name}: [u128; 94] = [\n${rows.map((row) => `    ${row},`).join('\n')}\n];\n`
writeFileSync(
  resolve(here, '../../crates/kit/src/text/inline/ascii.rs'),
  `// @generated by apps/native/conformance/web/inlineFixtures.ts from Chromium itself. Don't edit it: run that.\n\n` +
    `//! Where Chromium breaks a line between two ASCII characters from "!" to "~": row \`first - '!'\`, bit\n` +
    `//! \`second - '!'\`. It reads these from a table of its own rather than from UAX #14.\n\n` +
    table('NORMAL', '`word-break: normal`.', pairs.normal!) +
    '\n' +
    table('BREAK_ALL', '`word-break: break-all`.', pairs['break-all']!),
)
/*
 * A line cut short with "…" keeps the boxes of what it hides, so where it ends is read from its pixels: for each line
 * of a fixture that cuts its lines, the right edge of its rightmost dark pixel, from the block's left.
 */
const inks: Record<number, number[]> = {}
for (const [index, fixture] of fixtures.entries()) {
  if (!fixture.ellipsis && !fixture.clamp) continue
  const shot = (await page.locator('.fixture').nth(index).screenshot()).toString('base64')
  const tops = [...new Set(read[index]!.rects.filter((rect) => rect.kind === 'text').map((rect) => Math.round(rect.y)))]
  const height = read[index]!.height
  const bands = tops
    .sort((one, two) => one - two)
    // A line's words in another size stand a little lower on it.
    .filter((top, at, all) => top < height && (at === 0 || top - all[at - 1]! > 6))
    .map((top, at, all) => [top, Math.min(all[at + 1] ?? height, height)] as const)
  inks[index] = await page.evaluate(
    async ({ shot, bands }) => {
      const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${shot}`)).blob())
      const canvas = new OffscreenCanvas(image.width, image.height)
      const context = canvas.getContext('2d')!
      context.drawImage(image, 0, 0)
      const { data, width } = context.getImageData(0, 0, image.width, image.height)
      return bands.map(([top, bottom]) => {
        let right = 0
        for (let y = top; y < bottom; y++)
          for (let x = width - 1; x >= right; x--) {
            const at = (y * width + x) * 4
            if (data[at]! * 0.3 + data[at + 1]! * 0.59 + data[at + 2]! * 0.11 < 100) {
              right = x + 1
              break
            }
          }
        return right
      })
    },
    { shot, bands },
  )
}
await browser.close()
await server.stop()
const out = Object.fromEntries(
  fixtures.map((fixture, index) => [fixture.name, inks[index] ? { ...read[index], ink: inks[index] } : read[index]]),
)
writeFileSync(join(tests, 'chromium.json'), `${JSON.stringify(out, null, 1)}\n`)
process.stdout.write(`inline fixtures: ${fixtures.length} read from Chromium\n`)
