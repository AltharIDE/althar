/*
 * The diagrams the gallery's stories show, drawn: mermaid is a web library with no native counterpart, so the app has
 * its web helper draw a diagram, and the gallery, which has no helper, is given each one its stories hold, drawn here
 * by the kit's own drawing (diagrams/inPage.ts) in Chromium, in the Storybook's page for its fonts and tokens.
 *
 *   bun apps/native/scripts/diagrams.ts --static <built Storybook> [--check]
 *
 * It writes crates/gallery/data/diagrams.json: for each theme and source, the drawing's shapes and words, or mermaid's
 * error. Run it when a diagram among the stories changes, or how the kit draws one. With --check it writes nothing and
 * fails where the file isn't what it would write.
 */

import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { delimiter, join, relative } from 'node:path'

import type { NativeDiagram } from './diagrams/inPage'

const native = join(import.meta.dir, '..')
const data = join(native, 'crates/gallery/data')
const output = join(data, 'diagrams.json')

const argv = process.argv.slice(2)
const check = argv.includes('--check')
const storybook = argv[argv.indexOf('--static') + 1] ?? ''
if (!argv.includes('--static') || !existsSync(join(storybook, 'iframe.html'))) {
  console.error('diagrams: --static needs the folder of a built Storybook')
  process.exit(2)
}

/** Every mermaid block closed in the gallery's data, by its source, as Markdown reads it. */
const sources = () => {
  const found = new Set<string>()
  const read = (value: unknown): void => {
    if (typeof value === 'string') {
      for (const [, source] of value.matchAll(/^```mermaid[ \t]*\n([\s\S]*?)\n```[ \t]*$/gm)) found.add(source!)
    } else if (value !== null && typeof value === 'object') {
      // A markdown file read as a diff's lines: the file as it is now.
      if (Array.isArray(value) && value.every((line) => typeof line?.kind === 'string')) {
        read(value.flatMap((line) => (line.kind === 'removed' || line.kind === 'hunk' ? [] : [line.text])).join('\n'))
      }
      Object.values(value).forEach(read)
    }
  }
  for (const folder of ['stories', 'fixtures']) {
    for (const file of readdirSync(join(data, folder), { recursive: true, encoding: 'utf8' })) {
      if (file.endsWith('.json')) read(JSON.parse(readFileSync(join(data, folder, file), 'utf8')))
    }
  }
  return [...found].sort()
}

type Entry = { theme: 'light' | 'dark'; source: string } & (NativeDiagram | { error: string })

/** Playwright with its Chromium installed: this package's, or, where that isn't, one the machine came with. */
const chromium = (() => {
  for (const place of [import.meta.dir, ...(process.env['NODE_PATH'] ?? '').split(delimiter).filter(Boolean)]) {
    try {
      const found = createRequire(join(place, 'noop.js'))('playwright') as typeof import('playwright')
      if (existsSync(found.chromium.executablePath())) return found.chromium
    } catch {
      // Not there; the next place may have one.
    }
  }
  console.error('diagrams: no Playwright here has its Chromium installed')
  process.exit(2)
})()

const bundle = await Bun.build({ entrypoints: [join(import.meta.dir, 'diagrams/inPage.ts')], target: 'browser', format: 'iife' })
if (!bundle.success) throw new AggregateError(bundle.logs, 'The page’s script doesn’t build')
const script = await bundle.outputs[0]!.text()

const server = Bun.serve({
  port: 0,
  fetch: (request) => new Response(Bun.file(join(storybook, decodeURIComponent(new URL(request.url).pathname)))),
})
const browser = await chromium.launch()
const entries: Entry[] = []
try {
  for (const theme of ['light', 'dark'] as const) {
    const page = await browser.newPage()
    await page.goto(`http://localhost:${server.port}/iframe.html?id=thread-markdown--in-the-thread&viewMode=story&globals=theme:${theme}`)
    await page.waitForSelector('[data-thread-preview]')
    await page.evaluate(() => document.fonts.ready.then(() => undefined))
    await page.addScriptTag({ content: script })
    for (const source of sources()) {
      const drawn = await page.evaluate(
        ([source, theme]) =>
          (window as unknown as { drawNative: (source: string, theme: string) => Promise<NativeDiagram> })
            .drawNative(source!, theme!)
            .catch((error: unknown) => ({ error: (error instanceof Error ? error.message : String(error)).trim() })),
        [source, theme] as const,
      )
      entries.push({ theme, source, ...drawn })
    }
    await page.close()
  }
} finally {
  await browser.close()
  await server.stop(true)
}

const written = `${JSON.stringify(entries, null, 1)}\n`
const at = relative(process.cwd(), output)
if (!check) {
  writeFileSync(output, written)
  process.stdout.write(`wrote ${entries.length} diagrams: ${at}\n`)
} else if (!existsSync(output) || readFileSync(output, 'utf8') !== written) {
  console.error(`diagrams: ${at} isn't what the stories' diagrams draw: run bun run diagrams`)
  process.exit(1)
}
