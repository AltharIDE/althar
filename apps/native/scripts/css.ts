/*
 * The kit's CSS, compiled for the native kit's style engine (apps/native/crates/kit/src/css): every CSS module of
 * packages/ui/src and base.css, and the window's own (apps/desktop/src/renderer's), read here once and written as
 * records the engine reads without parsing CSS's structure again. It writes
 *
 *   apps/native/crates/kit/src/css/compiled.txt      the components' modules and styles/base.css
 *   apps/native/crates/gallery/data/css/stories.txt  the stories' own modules (*.stories.module.css)
 *   apps/native/crates/window/src/styles/compiled.txt  the window's screens' modules, by their path under
 *                                                    apps/desktop/src (`renderer/features/…`), ranked after the kit's
 *
 * and with `--check` writes nothing and fails where a file isn't what it would write.
 *
 *   bun apps/native/scripts/css.ts [--check]
 *
 * A file is lines, each a record by its first letter:
 *
 *   S <path> [<rank>]          a sheet, by its path under packages/ui/src (the window's under apps/desktop/src), and
 *                              where it stands in the cascade: the order the bundle loads it in (base.css 0; a
 *                              story's own module has none, and stands after the kit's; the window's stand after
 *                              every one of the kit's, in the order the window's bundle loads them). Everything to the
 *                              next S is its
 *   Q <n> media <terms>        a condition rules below name by its number: a media query as its terms, all of which
 *   Q <n> container <name|-> <terms>   must hold (`width<=640`, `reduced-motion=reduce`, `hover=none`), a container
 *   Q <n> starting             query, or @starting-style
 *   X <class> <path>#<class>   `composes`: an element given the first class has the second too
 *   P <name> <inherits> <syntax> | <initial>   @property
 *   R <conditions|-> <selector>   a rule: one line for each selector of its list, then its declarations
 *   D <name> <value>           a declaration (`D !<name> <value>` where it is !important)
 *   K <conditions|-> <name>    @keyframes, then for each frame
 *   F <percent> …              the frame's offsets (from is 0, to is 100), then its declarations
 *
 * It reads strictly and stops on what it doesn't know (an at-rule, a media feature, nesting) rather than guess: what
 * the engine makes of a selector or a value is the engine's (its tests read every sheet written here).
 */

import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, resolve, sep } from 'node:path'

const root = resolve(import.meta.dir, '../../..')
const kit = join(root, 'packages/ui/src')
const desktop = join(root, 'apps/desktop/src')
const renderer = join(desktop, 'renderer')
const outputs = {
  kit: join(root, 'apps/native/crates/kit/src/css/compiled.txt'),
  stories: join(root, 'apps/native/crates/gallery/data/css/stories.txt'),
  window: join(root, 'apps/native/crates/window/src/styles/compiled.txt'),
}

function stop(where: string, why: string): never {
  throw new Error(`${where}: ${why}`)
}

/** CSS without its comments, strings kept as they are. */
function uncommented(css: string): string {
  let out = ''
  let at = 0
  while (at < css.length) {
    const letter = css[at]!
    if (letter === '"' || letter === "'") {
      let end = at + 1
      while (end < css.length && css[end] !== letter) end += css[end] === '\\' ? 2 : 1
      out += css.slice(at, end + 1)
      at = end + 1
    } else if (letter === '/' && css[at + 1] === '*') {
      const end = css.indexOf('*/', at + 2)
      if (end < 0) break
      out += ' '
      at = end + 2
    } else {
      out += letter
      at += 1
    }
  }
  return out
}

/** `text` split at each `separator` outside brackets and strings. */
function splitTop(text: string, separator: string): string[] {
  const parts: string[] = []
  let depth = 0
  let start = 0
  for (let at = 0; at < text.length; at++) {
    const letter = text[at]!
    if (letter === '"' || letter === "'") {
      at += 1
      while (at < text.length && text[at] !== letter) at += text[at] === '\\' ? 2 : 1
    } else if (letter === '(' || letter === '[') depth += 1
    else if (letter === ')' || letter === ']') depth -= 1
    else if (letter === separator && depth === 0) {
      parts.push(text.slice(start, at))
      start = at + 1
    }
  }
  parts.push(text.slice(start))
  return parts
}

const squeeze = (text: string) => text.replace(/\s+/g, ' ').trim()

type Item =
  | { kind: 'declaration'; name: string; value: string; important: boolean }
  | { kind: 'block'; prelude: string; items: Item[] }
  | { kind: 'statement'; text: string }

/** The items of a block's body, from `at`; where its `}` is (or the end of the text). */
function items(css: string, at: number, where: string): { items: Item[]; end: number } {
  const found: Item[] = []
  let start = at
  let depth = 0
  for (; at < css.length; at++) {
    const letter = css[at]!
    if (letter === '"' || letter === "'") {
      at += 1
      while (at < css.length && css[at] !== letter) at += css[at] === '\\' ? 2 : 1
    } else if (letter === '(' || letter === '[') depth += 1
    else if (letter === ')' || letter === ']') depth -= 1
    else if (depth > 0) continue
    else if (letter === ';' || letter === '}') {
      const text = squeeze(css.slice(start, at))
      if (text.startsWith('@')) found.push({ kind: 'statement', text })
      else if (text) {
        const colon = text.indexOf(':')
        if (colon < 0) stop(where, `not a declaration: ${text}`)
        let value = text.slice(colon + 1).trim()
        const important = /!\s*important$/.test(value)
        if (important) value = value.replace(/!\s*important$/, '').trim()
        found.push({ kind: 'declaration', name: text.slice(0, colon).trim(), value, important })
      }
      if (letter === '}') return { items: found, end: at }
      start = at + 1
    } else if (letter === '{') {
      const prelude = squeeze(css.slice(start, at))
      const inner = items(css, at + 1, where)
      found.push({ kind: 'block', prelude, items: inner.items })
      at = inner.end
      start = at + 1
    }
  }
  if (squeeze(css.slice(start))) stop(where, `unfinished: ${squeeze(css.slice(start))}`)
  return { items: found, end: css.length }
}

/** One `(feature: value)` or `(feature < value)` of a media or container query, as the engine's term. */
function term(feature: string, where: string): string {
  const px = (value: string) => {
    const read = /^(-?[\d.]+)px$/.exec(value.trim())
    if (!read) stop(where, `a length that isn't px in a query: ${value}`)
    return read[1]!
  }
  const range = /^(width|height)\s*(<=|>=|<|>)\s*(.+)$/.exec(feature)
  if (range) return `${range[1]}${range[2]}${px(range[3]!)}`
  const [name, value] = feature.split(':').map((part) => part.trim())
  if (!name || value === undefined) stop(where, `a query it doesn't read: (${feature})`)
  switch (name) {
    case 'max-width':
      return `width<=${px(value)}`
    case 'min-width':
      return `width>=${px(value)}`
    case 'max-height':
      return `height<=${px(value)}`
    case 'min-height':
      return `height>=${px(value)}`
    case 'prefers-reduced-motion':
      return `reduced-motion=${value}`
    case 'prefers-color-scheme':
      return `scheme=${value}`
    case 'hover':
    case 'pointer':
    case 'forced-colors':
    case 'prefers-contrast':
      return `${name}=${value}`
    default:
      return stop(where, `a query feature it doesn't know: ${name}`)
  }
}

function terms(query: string, where: string): string {
  if (/\b(not|or)\b|,/.test(query)) stop(where, `a query with not, or, or a list: ${query}`)
  return query
    .split(/\band\b/)
    .map((part) => {
      const inner = /^\((.*)\)$/.exec(part.trim())
      if (!inner) stop(where, `a query it doesn't read: ${query}`)
      return term(inner[1]!.trim(), where)
    })
    .join(' ')
}

function condition(prelude: string, where: string): string | undefined {
  if (prelude.startsWith('@media ')) return `media ${terms(prelude.slice(7), where)}`
  if (prelude.startsWith('@container ')) {
    const named = /^([\w-]+)\s+(\(.*)$/.exec(prelude.slice(11).trim())
    return named ? `container ${named[1]} ${terms(named[2]!, where)}` : `container - ${terms(prelude.slice(11), where)}`
  }
  if (prelude === '@starting-style') return 'starting'
  return undefined
}

/** A sheet's records: `path` as it is named, read from `file` (the kit's own path under packages/ui/src). */
function sheet(path: string, file = join(kit, path)): string[] {
  const where = path
  const lines: string[] = [`S ${path}`]
  const conditions: string[] = []
  const body: string[] = []
  const numbered = (text: string) => {
    let at = conditions.indexOf(text)
    if (at < 0) at = conditions.push(text) - 1
    return at + 1
  }
  const under = (stack: number[]) => (stack.length ? stack.join(',') : '-')
  const declare = (list: Item[], selectors: string[] | undefined) => {
    const declarations = list.filter((item) => item.kind === 'declaration')
    const written: string[] = []
    for (const item of declarations) {
      if (item.name === 'composes') {
        if (file !== join(kit, path)) stop(where, "composes outside the kit, which the window's sheet does not read")
        const single = selectors?.length === 1 ? /^\.([\w-]+)$/.exec(selectors[0]!) : null
        if (!single) stop(where, `composes under ${selectors?.join(', ')}`)
        const from = /^(.*?)\s+from\s+['"](.*)['"]$/.exec(item.value)
        const target = from
          ? relative(kit, resolve(dirname(join(kit, path)), from[2]!))
              .split(sep)
              .join('/')
          : path
        for (const name of (from ? from[1]! : item.value).split(/\s+/)) {
          lines.push(`X ${single[1]} ${target}#${name}`)
        }
      } else written.push(`D ${item.important ? '!' : ''}${item.name} ${item.value}`)
    }
    return written
  }
  const walk = (list: Item[], stack: number[]) => {
    for (const item of list) {
      if (item.kind === 'declaration') stop(where, `a declaration outside a rule: ${item.name}`)
      if (item.kind === 'statement') {
        if (item.text.startsWith('@import ')) continue
        stop(where, `a statement it doesn't know: ${item.text}`)
      }
      const { prelude } = item
      const within = condition(prelude, where)
      if (within) {
        walk(item.items, [...stack, numbered(within)])
      } else if (prelude.startsWith('@keyframes ')) {
        body.push(`K ${under(stack)} ${prelude.slice(11).trim()}`)
        for (const frame of item.items) {
          if (frame.kind !== 'block') stop(where, `in @keyframes: ${JSON.stringify(frame)}`)
          const offsets = frame.prelude.split(',').map((offset) => {
            const text = offset.trim()
            if (text === 'from') return '0'
            if (text === 'to') return '100'
            const percent = /^([\d.]+)%$/.exec(text)
            if (!percent) stop(where, `a keyframe at ${text}`)
            return percent[1]!
          })
          body.push(`F ${offsets.join(' ')}`, ...declare(frame.items, undefined))
        }
      } else if (prelude.startsWith('@property ')) {
        const get = (name: string) => {
          const found = item.items.find((own) => own.kind === 'declaration' && own.name === name)
          return found?.kind === 'declaration' ? found.value : ''
        }
        lines.push(`P ${prelude.slice(10).trim()} ${get('inherits')} ${get('syntax')} | ${get('initial-value')}`)
      } else if (prelude.startsWith('@')) {
        stop(where, `an at-rule it doesn't know: ${prelude}`)
      } else {
        const selectors = splitTop(prelude, ',').map(squeeze)
        if (selectors.some((selector) => selector.includes('&'))) stop(where, `nesting: ${prelude}`)
        const own = declare(item.items, selectors)
        if (own.length) {
          body.push(...selectors.map((selector) => `R ${under(stack)} ${selector}`), ...own)
        }
        // A rule's own at-rules (`@starting-style`, a query inside it): the same selectors, under it.
        for (const inner of item.items) {
          if (inner.kind !== 'block') continue
          const nested = condition(inner.prelude, where)
          if (!nested) stop(where, `nesting: ${inner.prelude} in ${prelude}`)
          const under_it = [...stack, numbered(nested)]
          const theirs = declare(inner.items, selectors)
          if (inner.items.some((deep) => deep.kind === 'block')) {
            stop(where, `nesting under ${inner.prelude} in ${prelude}`)
          }
          if (theirs.length) body.push(...selectors.map((selector) => `R ${under(under_it)} ${selector}`), ...theirs)
        }
      }
    }
  }
  const css = uncommented(readFileSync(file, 'utf8'))
  walk(items(css, 0, where).items, [])
  conditions.forEach((text, at) => lines.push(`Q ${at + 1} ${text}`))
  return [...lines, ...body]
}

function modules(folder: string, found: string[] = []): string[] {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const path = join(folder, entry.name)
    if (entry.isDirectory()) modules(path, found)
    else if (entry.name.endsWith('.module.css')) found.push(relative(kit, path).split(sep).join('/'))
  }
  return found
}

/** Every file under `folder` whose name `keep` takes, by its path under packages/ui/src. */
function files(folder: string, keep: (name: string) => boolean, found: string[] = []): string[] {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const path = join(folder, entry.name)
    if (entry.isDirectory()) files(path, keep, found)
    else if (keep(entry.name)) found.push(relative(kit, path).split(sep).join('/'))
  }
  return found
}

/** The file an import of `specifier` from `from` loads, under packages/ui/src; none where it is a package's. */
function imported(from: string, specifier: string): string | undefined {
  if (!specifier.startsWith('.')) return undefined
  const base = relative(kit, resolve(dirname(join(kit, from)), specifier))
    .split(sep)
    .join('/')
  const tries = /\.(css|tsx?)$/.test(base) ? [base] : [`${base}.ts`, `${base}.tsx`, `${base}/index.ts`, `${base}/index.tsx`]
  return tries.find((path) => existsSync(join(kit, path)))
}

/**
 * Where each CSS module stands in the cascade: the order the bundle loads the kit's CSS in, as ES modules are
 * evaluated. From each of the kit's entries in the order package.json names them, a file's imports are followed in
 * the order it writes them, each file once, and a CSS module stands where it is first imported, after the modules
 * whose classes it `composes` (css-loader imports them first). What is imported with `import()` loads after
 * everything imported outright, and a file no entry reaches after that. base.css is 0.
 */
function ranks(): Map<string, number> {
  const order = new Map<string, number>([['styles/base.css', 0]])
  const seen = new Set<string>()
  const later: string[] = []
  const place = (css: string) => {
    if (order.has(css)) return
    // A module whose classes this one composes loads first.
    const text = uncommented(readFileSync(join(kit, css), 'utf8'))
    for (const composed of text.matchAll(/composes\s*:[^;}]*?\sfrom\s+['"]([^'"]+)['"]/g)) {
      const path = imported(css, composed[1]!)
      if (path && path !== css) place(path)
    }
    if (!order.has(css)) order.set(css, order.size)
  }
  const visit = (file: string) => {
    if (seen.has(file)) return
    seen.add(file)
    if (file.endsWith('.module.css')) return place(file)
    if (!/\.tsx?$/.test(file)) return
    const code = readFileSync(join(kit, file), 'utf8')
    const statement = /^\s*(?:import|export)\s+(type\s+)?(?:([^;'"()=]*?)\s+from\s+)?['"]([^'"]+)['"]|\bimport\(\s*['"]([^'"]+)['"]\s*\)/gm
    for (const [, type, names, specifier, dynamic] of code.matchAll(statement)) {
      if (dynamic) {
        const path = imported(file, dynamic)
        if (path) later.push(path)
        continue
      }
      // What only names types is gone once compiled.
      if (type) continue
      const bindings = /^\{([^}]*)\}$/.exec(names?.trim() ?? '')?.[1]
      const listed = bindings
        ?.split(',')
        .map((one) => one.trim())
        .filter(Boolean)
      if (listed?.length && listed.every((one) => one.startsWith('type '))) continue
      const path = imported(file, specifier!)
      if (path) visit(path)
    }
  }
  const manifest = JSON.parse(readFileSync(join(kit, '../package.json'), 'utf8')) as { exports: Record<string, string> }
  for (const entry of Object.values(manifest.exports)) {
    const path = relative(kit, resolve(kit, '..', entry))
      .split(sep)
      .join('/')
    if (/\.tsx?$/.test(path)) visit(path)
  }
  while (later.length) visit(later.shift()!)
  const kept = (name: string) => /\.tsx?$/.test(name) && !/\.(stories|test|bench)\./.test(name)
  for (const file of files(kit, kept).sort()) visit(file)
  for (const css of modules(kit).sort()) if (!css.includes('.stories.')) place(css)
  return order
}

/** Every file under `folder` whose name `keep` takes, by its path under `base`. */
function under(base: string, folder: string, keep: (name: string) => boolean, found: string[] = []): string[] {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const path = join(folder, entry.name)
    if (entry.isDirectory()) under(base, path, keep, found)
    else if (keep(entry.name)) found.push(relative(base, path).split(sep).join('/'))
  }
  return found
}

/**
 * Where each of the window's CSS modules stands: after every one of the kit's (`from`), in the order the window's
 * bundle loads them, as `ranks` finds the kit's: from its entry, main.tsx, each file's own imports followed in the order
 * it writes them, each once, what it imports with `import()` after everything imported outright, and a file it never
 * reaches after that. A package's import is the kit's, ranked already.
 */
function windowRanks(from: number): Map<string, number> {
  const order = new Map<string, number>()
  const seen = new Set<string>()
  const later: string[] = []
  const importedHere = (file: string, specifier: string) => {
    if (!specifier.startsWith('.')) return undefined
    const base = relative(desktop, resolve(dirname(join(desktop, file)), specifier))
      .split(sep)
      .join('/')
    if (base.startsWith('..')) return undefined
    const tries = /\.(css|tsx?)$/.test(base) ? [base] : [`${base}.ts`, `${base}.tsx`, `${base}/index.ts`, `${base}/index.tsx`]
    return tries.find((path) => existsSync(join(desktop, path)))
  }
  const place = (css: string) => {
    if (!order.has(css)) order.set(css, from + order.size)
  }
  const visit = (file: string) => {
    if (seen.has(file)) return
    seen.add(file)
    if (file.endsWith('.module.css')) return place(file)
    if (!/\.tsx?$/.test(file)) return
    const code = readFileSync(join(desktop, file), 'utf8')
    const statement = /^\s*(?:import|export)\s+(type\s+)?(?:([^;'"()=]*?)\s+from\s+)?['"]([^'"]+)['"]|\bimport\(\s*['"]([^'"]+)['"]\s*\)/gm
    for (const [, type, names, specifier, dynamic] of code.matchAll(statement)) {
      if (dynamic) {
        const path = importedHere(file, dynamic)
        if (path) later.push(path)
        continue
      }
      if (type) continue
      const bindings = /^\{([^}]*)\}$/.exec(names?.trim() ?? '')?.[1]
      const listed = bindings
        ?.split(',')
        .map((one) => one.trim())
        .filter(Boolean)
      if (listed?.length && listed.every((one) => one.startsWith('type '))) continue
      const path = importedHere(file, specifier!)
      if (path) visit(path)
    }
  }
  visit('renderer/main.tsx')
  while (later.length) visit(later.shift()!)
  const kept = (name: string) => /\.tsx?$/.test(name) && !/\.(stories|test|bench)\./.test(name)
  for (const file of under(desktop, renderer, kept).sort()) visit(file)
  for (const css of windowModules) place(css)
  return order
}

const windowModules = under(desktop, renderer, (name) => name.endsWith('.module.css')).sort()

const all = modules(kit).sort()
const rank = ranks()
const windowRank = windowRanks(rank.size)
const ranked = (path: string) => {
  const lines = sheet(path)
  if (rank.has(path)) lines[0] = `S ${path} ${rank.get(path)}`
  return lines
}
const head = '# Written by apps/native/scripts/css.ts from packages/ui/src: never edited by hand.'
const written = {
  kit: [head, ...['styles/base.css', ...all.filter((path) => !path.includes('.stories.'))].flatMap(ranked)],
  stories: [head, ...all.filter((path) => path.includes('.stories.')).flatMap((path) => sheet(path))],
  window: [
    '# Written by apps/native/scripts/css.ts from apps/desktop/src/renderer: never edited by hand.',
    ...windowModules.flatMap((path) => {
      const lines = sheet(path, join(desktop, path))
      lines[0] = `S ${path} ${windowRank.get(path)}`
      return lines
    }),
  ],
}

const check = process.argv.includes('--check')
let stale = false
for (const [name, lines] of Object.entries(written)) {
  const path = outputs[name as keyof typeof outputs]
  const text = `${lines.join('\n')}\n`
  if (check) {
    if (!existsSync(path) || readFileSync(path, 'utf8') !== text) {
      console.error(`${relative(root, path)} isn't what scripts/css.ts writes: run \`bun run css\``)
      stale = true
    }
  } else {
    mkdirSync(dirname(path), { recursive: true })
    writeFileSync(path, text)
    process.stdout.write(`${relative(root, path)}: ${lines.filter((line) => line.startsWith('S ')).length} sheets\n`)
  }
}
if (stale) process.exit(1)
