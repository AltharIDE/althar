/*
 * The proof that nothing of the Electron app was left out (README, "Parity"), read from the code of both apps and never
 * from a plan: each thing Electron's window is made of, with where the native app has it. `parity.test.ts` fails where one
 * has no place. What a run of either app reaches is measured, not said: with ALTHAR_REACHED naming a file, a hook build of
 * the native app writes each class it draws there, and this reads a folder of them, a file a spec.
 *
 *   bun apps/native/conformance/ledger/parity.ts --specs <folder> [--stories <file>] [--channels <folder>]
 *
 * writes conformance/parity.json: the counts, what reaches each channel and style module, and what nothing reaches.
 *
 *   bun apps/native/conformance/ledger/parity.ts --more <file>
 *
 * keeps what was measured, and takes out of what nothing reaches the classes in the file: what new stories draw, as the
 * gallery's capture of them wrote it (ALTHAR_REACHED), with no specs run again.
 */

import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'

import { CHANNELS } from './channels'
import { DRAWN } from './drawn'

const root = resolve(import.meta.dir, '../../../..')
const crates = join(root, 'apps/native/crates')

const filesIn = (folder: string, ends: RegExp): string[] =>
  readdirSync(folder, { recursive: true, encoding: 'utf8' })
    .filter((name) => ends.test(name) && !/(^|\/)(target|node_modules|generated)\//.test(name))
    .map((name) => join(folder, name))

const read = (path: string) => readFileSync(path, 'utf8')
const once = <T>(make: () => T) => {
  let made: { readonly value: T } | undefined
  return () => (made ??= { value: make() }).value
}

const rust = once(() => filesIn(crates, /\.rs$/).map((path) => ({ path: relative(crates, path), text: read(path) })))

/* ---- the channels between Electron's window and its main process ---- */

export const channels = once(() => [
  ...new Set([...read(join(root, 'apps/desktop/src/channels/channels.ts')).matchAll(/^ {2}'(althar:[^']+)'/gm)].map((one) => one[1]!)),
])

/** What is wrong with a channel's counterpart: none is given, or what it names isn't there. */
export const channelGaps = () => {
  const gaps: string[] = []
  for (const channel of channels()) {
    const one = CHANNELS[channel]
    if (one === undefined) {
      gaps.push(`${channel}: no counterpart is given (channels.ts)`)
      continue
    }
    if (one.to !== undefined) {
      const [file = '', fn = ''] = one.to.split('#')
      const path = join(crates, file)
      if (!existsSync(path)) gaps.push(`${channel}: ${file} isn't there`)
      else if (fn !== '' && !new RegExp(`\\bfn (r#)?${fn}\\b`).test(read(path))) gaps.push(`${channel}: ${file} has no fn ${fn}`)
    } else if (!('none' in one.by)) gaps.push(`${channel}: nothing in native, and no reason`)
    if ('spec' in one.by && !existsSync(join(root, 'apps/desktop/e2e', `${one.by.spec}.spec.ts`)))
      gaps.push(`${channel}: there is no spec ${one.by.spec}`)
    if ('test' in one.by) {
      const path = join(crates, one.by.test)
      if (!existsSync(path) || !/#\[(\w+::)*test/.test(read(path))) gaps.push(`${channel}: ${one.by.test} has no tests`)
    }
  }
  for (const channel of Object.keys(CHANNELS)) if (!channels().includes(channel)) gaps.push(`${channel}: Electron has no such channel`)
  return gaps
}

/* ---- the styles, which both apps draw from: a class native never names is a part or a state it may never draw ---- */

const sources = ['packages/ui/src', 'apps/desktop/src'] as const

const scripts = once(() =>
  sources
    .flatMap((folder) => filesIn(join(root, folder), /\.tsx?$/))
    .filter((path) => !/\.stories\.tsx$|\/storybook\//.test(path))
    .map((path) => ({ path, text: read(path) })),
)

export interface Styles {
  /** As native names it: from the kit's or the renderer's root. */
  readonly module: string
  /** The classes Electron's own code uses. */
  readonly classes: readonly string[]
  readonly unnamed: readonly string[]
  /** Its `@keyframes`, each with the classes that play it. */
  readonly motions: readonly { readonly name: string; readonly classes: readonly string[] }[]
}

/** Every style module something of Electron's draws with, and which of its classes no Rust names beside it. */
export const styles = once((): readonly Styles[] => {
  const crateOf = (path: string) => path.split('/')[0]!
  const wordsOf = new Map<string, Set<string>>()
  for (const { path, text } of rust()) {
    const words = wordsOf.get(crateOf(path)) ?? new Set<string>()
    wordsOf.set(crateOf(path), words)
    for (const said of text.matchAll(/"((?:[^"\\\n]|\\.)*)"/g)) for (const word of said[1]!.split(/[\s{}.]+/)) words.add(word)
  }
  // Who names each module, on each side.
  const importersOf = new Map<string, string[]>()
  for (const { path: by, text } of scripts())
    for (const one of text.matchAll(/from '([^']*\.module\.css)'/g)) {
      const path = resolve(dirname(by), one[1]!)
      importersOf.set(path, [...(importersOf.get(path) ?? []), text])
    }
  const usersOf = new Map<string, string[]>()
  for (const { path: by, text } of rust())
    if (!by.startsWith('tokens/'))
      for (const one of text.matchAll(/"([\w/-]+\.module\.css)"/g)) usersOf.set(one[1]!, [...(usersOf.get(one[1]!) ?? []), crateOf(by)])
  return sources.flatMap((folder) =>
    filesIn(join(root, folder), /\.module\.css$/).flatMap((path) => {
      const importers = importersOf.get(path)
      if (importers === undefined) return []
      const module = relative(join(root, folder), path)
      const css = read(path).replace(/\/\*[\s\S]*?\*\//g, '')
      const used = importers.join('\n')
      const uses = (name: string) => new RegExp(`\\.${name}\\b|['"\`]${name}['"\`]`).test(used)
      const classes = [...new Set([...css.matchAll(/\.([A-Za-z_][\w-]*)(?=[^;{}]*\{)/g)].map((one) => one[1]!))].filter(uses)
      const named = [...new Set(usersOf.get(module))].map((crate) => wordsOf.get(crate)!)
      const motions = [...css.matchAll(/@keyframes ([\w-]+)/g)].map((one) => ({
        name: one[1]!,
        classes: [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)]
          .filter((rule) => new RegExp(`animation(-name)?:[^;]*\\b${one[1]}\\b`).test(rule[2]!))
          .flatMap((rule) => [...rule[1]!.matchAll(/\.([A-Za-z_][\w-]*)/g)].map((found) => found[1]!)),
      }))
      return [{ module, classes, unnamed: classes.filter((name) => !named.some((words) => words.has(name))), motions }]
    }),
  )
})

/** The classes nothing accounts for, and what `DRAWN` accounts for that needs none any more. */
export const styleGaps = () => {
  const gaps: string[] = []
  for (const { module, unnamed } of styles()) {
    const accounted = DRAWN[module]?.classes.split(' ') ?? []
    for (const name of unnamed) if (!accounted.includes(name)) gaps.push(`${module} .${name}: no Rust names it (drawn.ts)`)
    for (const name of accounted)
      if (!unnamed.includes(name)) gaps.push(`${module} .${name}: accounted for in drawn.ts, and named after all`)
  }
  const known = new Set(styles().map((one) => one.module))
  for (const module of Object.keys(DRAWN)) if (!known.has(module)) gaps.push(`${module}: in drawn.ts, and Electron draws nothing with it`)
  return gaps
}

/** Keyframes no class plays: what plays them in each app. */
const PLAYED: Readonly<Record<string, string>> = {
  'renderer/features/workspaces/Connect.module.css': 'kit/src/motion/page_turn.rs',
  'renderer/features/project/Asides.module.css': 'window/src/features/board/landing.rs',
}

/** Every `@keyframes`, and whether native plays it: from the sheet, by a class it names, or in Rust, by what draws it. */
export const motions = once(() =>
  styles().flatMap(({ module, unnamed, motions: all }) =>
    all.map(({ name, classes }) => {
      const sheet = classes.some((one) => !unnamed.includes(one))
      const rustly =
        classes.length === 0 ? PLAYED[module] !== undefined && existsSync(join(crates, PLAYED[module])) : DRAWN[module] !== undefined
      return { module, name, native: sheet || rustly }
    }),
  ),
)

/* ---- the screens: a folder of the window's features, by the same name in both ---- */

export const screens = once(() => {
  // Named otherwise: what stands in the window's place while it can't open.
  const otherwise: Readonly<Record<string, string>> = { update: 'window/src/views/window.rs' }
  const inElectron = readdirSync(join(root, 'apps/desktop/src/renderer/features'), { withFileTypes: true })
  const snake = (name: string) => name.replace(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`)
  return inElectron
    .filter((one) => one.isDirectory())
    .map(({ name }) => ({ name, native: existsSync(join(crates, otherwise[name] ?? `window/src/features/${snake(name)}`)) }))
})

/* ---- the settings: what the app and the workspace keep of the person's choices ---- */

export const settings = once(() => {
  const app = /PREFERENCES = \{([\s\S]*?)\n\}/.exec(read(join(root, 'apps/desktop/src/main/preferences/appPreferences.ts')))
  const own = /AppSettings = [\s\S]*?\{([\s\S]*?)\n\}\)/.exec(read(join(root, 'packages/contracts/src/api/settings.ts')))
  if (app === null || own === null) throw new Error('The settings are no longer written as this reads them.')
  const names = [
    ...[...app[1]!.matchAll(/^ {2}(?:readonly )?(\w+)\??:/gm)].map((one) => one[1]!),
    ...[...own[1]!.matchAll(/^ {2}(\w+):/gm)].map((one) => one[1]!),
  ]
  const window = rust().filter(({ path }) => /^(window|app|shell)\/src/.test(path))
  return names.map((name) => {
    const snake = name.replace(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`)
    const says = new RegExp(`"${name}"|\\b${snake}\\b`)
    return { name, native: window.some(({ text }) => says.test(text)) }
  })
})

/* ---- the shortcuts: the keys each part answers ---- */

const KEYS: Readonly<Record<string, string>> = {
  ArrowUp: 'up',
  ArrowDown: 'down',
  ArrowLeft: 'left',
  ArrowRight: 'right',
  ' ': 'space',
  Comma: ',',
  Backquote: '`',
}

/** The keys a part of Electron's answers that no Rust of the same area names. */
export const keyGaps = () => {
  const gaps: string[] = []
  for (const { path, text } of scripts()) {
    const at = relative(root, path)
    const feature = /renderer\/(features|shared)\/([^/]+)\//.exec(at)
    const area = /packages\/ui\/src\/([^/]+)\//.exec(at)
    if (feature === null && area === null) continue
    const code = text.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '')
    const keys = new Set(
      [...code.matchAll(/\b(?:event|e|key|native)\.(?:key(?:\.toLowerCase\(\))?|code) ?(?:===|!==) ?'([^']+)'/g)].map((one) => one[1]!),
    )
    if (keys.size === 0) continue
    const snake = feature?.[2]!.replace(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`)
    const homes = feature
      ? [`window/src/${feature[1]}/${snake}/`, 'window/src/views/', 'window/src/shared/']
      : [`kit-${area![1]}/`, 'kit/', 'terminal/']
    const near = rust().filter(({ path: by }) => homes.some((home) => by.startsWith(home)))
    for (const key of keys) {
      const name = KEYS[key] ?? key.toLowerCase().replace(/^key/, '')
      const says = `(?:[\\w]+-)*${name.replace(/[^\w]/g, '\\$&')}`
      if (!near.some(({ text: by }) => new RegExp(`"${says}"`, 'i').test(by))) gaps.push(`${at}: ${key}`)
    }
  }
  return gaps
}

/* ---- the file ---- */

const linesOf = (path: string) => [
  ...new Set(
    read(path)
      .split('\n')
      .filter((line) => line !== ''),
  ),
]

/** What each file of a folder of reached files holds, by the spec it is named for. */
const reachedIn = (folder: string) => {
  const by = new Map<string, string[]>()
  for (const name of readdirSync(folder)
    .filter((one) => one.endsWith('.txt'))
    .toSorted())
    for (const line of linesOf(join(folder, name))) by.set(line, [...(by.get(line) ?? []), name.slice(0, -'.txt'.length)])
  return by
}

interface Measured {
  readonly counts: { readonly classes: { readonly drawn: number } }
  readonly styles: Readonly<Record<string, { readonly stories: boolean; readonly unreached?: readonly string[] }>>
}

/** What was measured, less what these reached lines draw of what nothing reached. */
const drawnToo = <T extends Measured>(measured: T, more: ReadonlySet<string>) => {
  let found = 0
  const styles = Object.entries(measured.styles).map(([module, { unreached = [], ...one }]) => {
    const left = unreached.filter((name) => !more.has(`${module}\t${name}`))
    found += unreached.length - left.length
    const stories = one.stories || left.length < unreached.length
    return [module, { ...one, stories, ...(left.length === 0 ? {} : { unreached: left }) }] as const
  })
  const { counts } = measured
  const classes = { ...counts.classes, drawn: counts.classes.drawn + found }
  return { ...measured, counts: { ...counts, classes }, styles: Object.fromEntries(styles) }
}

const out = resolve(import.meta.dir, '../parity.json')
const write = (written: Measured) => {
  writeFileSync(out, `${JSON.stringify(written, null, 2)}\n`)
  process.stdout.write(`${relative(process.cwd(), out)}\n${JSON.stringify(written.counts, null, 2)}\n`)
}

const measure = () => {
  const given = new Map<string, string>()
  const argv = process.argv.slice(2)
  for (let at = 0; at < argv.length; at += 2) given.set(argv[at]!.replace(/^--/, ''), argv[at + 1] ?? '')
  const more = given.get('more')
  if (more !== undefined) return write(drawnToo(JSON.parse(read(out)) as Measured, new Set(linesOf(more))))
  const specs = given.get('specs')
  if (specs === undefined) throw new Error('parity: --specs names the folder of what each spec reached.')
  const drawn = reachedIn(specs)
  const stories = given.has('stories') ? new Set(linesOf(given.get('stories')!)) : new Set<string>()
  const carried = given.has('channels') ? reachedIn(given.get('channels')!) : new Map<string, string[]>()
  const few = (all: readonly string[] | undefined) => (all === undefined ? [] : all.slice(0, 3))
  const modules = styles().map(({ module, classes, unnamed }) => {
    const named = classes.filter((name) => !unnamed.includes(name))
    const shown = (name: string) => drawn.has(`${module}\t${name}`) || stories.has(`${module}\t${name}`)
    return {
      module,
      classes: named.length,
      specs: few([...new Set(named.flatMap((name) => drawn.get(`${module}\t${name}`) ?? []))]),
      stories: named.some((name) => stories.has(`${module}\t${name}`)),
      unreached: named.filter((name) => !shown(name)),
    }
  })
  const reached = channels().map((channel) => {
    const { to, by } = CHANNELS[channel]!
    const measured = few(carried.get(channel))
    return [channel, { ...(to === undefined ? {} : { to }), ...(measured.length > 0 ? { specs: measured } : by) }] as const
  })
  const written = {
    about: 'Generated by apps/native/conformance/ledger/parity.ts (README, "Parity"); never edit it by hand.',
    counts: {
      screens: { all: screens().length, native: screens().filter((one) => one.native).length },
      settings: { all: settings().length, native: settings().filter((one) => one.native).length },
      channels: {
        all: channels().length,
        native: reached.filter(([, one]) => one.to !== undefined).length,
        bySpecs: reached.filter(([, one]) => 'specs' in one || 'spec' in one).length,
        byTests: reached.filter(([, one]) => 'test' in one).length,
      },
      classes: {
        all: styles().reduce((sum, one) => sum + one.classes.length, 0),
        named: modules.reduce((sum, one) => sum + one.classes, 0),
        drawn: modules.reduce((sum, one) => sum + one.classes - one.unreached.length, 0),
      },
      motions: { all: motions().length, native: motions().filter((one) => one.native).length },
    },
    channels: Object.fromEntries(reached),
    styles: Object.fromEntries(
      modules.map(({ module, unreached, ...rest }) => [module, { ...rest, ...(unreached.length === 0 ? {} : { unreached }) }]),
    ),
  }
  write(written)
}

if (import.meta.main) measure()
