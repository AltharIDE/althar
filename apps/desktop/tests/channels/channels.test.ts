// @vitest-environment node
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'

import { describe, expect, it } from 'vitest'

/*
 * The channels between the window and the main process are the ones
 * src/channels/channels.ts names, each once (AGENTS.md, "Where a change goes"). The
 * types hold what each carries and answers, where a channel goes through the
 * two ends, main/ipc/ipc.ts and preload/ipc.ts; this holds that nothing goes
 * round them, that no other channel is used on either side, and that every
 * one named is used on both, each in its own direction: asked by the preload
 * and answered by main, read at once and answered at once, said and heard,
 * told and heard. It reads the calls
 * in the code, never its comments, since a name only written down is no use.
 */

const src = join(import.meta.dirname, '../../src')

/**
 * A file's code with its comments taken out: strings, templates and regular expressions are kept as they are, so a `//` or
 * a quote inside one is no comment's start.
 */
const codeOf = (text: string) => {
  let code = ''
  let at = 0
  /* What each open brace closes: a block of code, or an expression in a template, after which the template goes on. */
  const braces: Array<'code' | 'template'> = []
  /* The last character of code read, which says whether a slash starts a regular expression or divides. */
  let last = ''
  /** Reads a string or a template's text from `at` to its end, or to an expression in it; whether it stopped at one. */
  const quoted = (quote: string) => {
    const start = at
    at++
    while (at < text.length && text[at] !== quote && !(quote === '`' && text[at] === '$' && text[at + 1] === '{'))
      at += text[at] === '\\' ? 2 : 1
    const expression = quote === '`' && text[at] === '$'
    at += expression ? 2 : 1
    code += text.slice(start, at)
    last = quote
    return expression
  }
  while (at < text.length) {
    const char = text[at]!
    const next = text[at + 1]
    if (char === '/' && next === '/') {
      while (at < text.length && text[at] !== '\n') at++
    } else if (char === '/' && next === '*') {
      const end = text.indexOf('*/', at + 2)
      at = end === -1 ? text.length : end + 2
      code += ' '
    } else if (char === "'" || char === '"') {
      quoted(char)
    } else if (char === '`') {
      if (quoted('`')) braces.push('template')
    } else if (char === '}' && braces.at(-1) === 'template') {
      // The expression ends, and the template's text goes on after it.
      braces.pop()
      if (quoted('`')) braces.push('template')
    } else if (
      char === '/' &&
      (last === '' || '(,=:[!&|?{};+-*%<>~^'.includes(last) || /\b(?:return|typeof|case|in|of|void)$/.test(code.trimEnd()))
    ) {
      const start = at
      let inClass = false
      at++
      while (at < text.length && (text[at] !== '/' || inClass)) {
        if (text[at] === '\\') at++
        else if (text[at] === '[') inClass = true
        else if (text[at] === ']') inClass = false
        at++
      }
      at++
      while (/[a-z]/i.test(text[at] ?? '')) at++
      code += text.slice(start, at)
      last = '/'
    } else {
      if (char === '{') braces.push('code')
      if (char === '}') braces.pop()
      code += char
      if (!/\s/.test(char)) last = char
      at++
    }
  }
  return code
}

const read = (path: string) => codeOf(readFileSync(join(src, path), 'utf8'))

/** The TypeScript files under a folder of src, by their path from src. */
const filesIn = (folder: string): ReadonlyArray<string> =>
  readdirSync(join(src, folder), { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && /\.tsx?$/.test(entry.name))
    .map((entry) => relative(src, join(entry.parentPath, entry.name)).replaceAll('\\', '/'))

/** A channel's name, as a string: any letter, digit, dash or underscore after `althar:`. */
const NAME = String.raw`'(althar:[\w-]+)'`

/** The channels each part of src/channels/channels.ts names, in the order it names them. */
const named = (() => {
  const text = read('channels/channels.ts')
  const part = (name: string) => {
    const start = text.indexOf(`export interface ${name} {`)
    const end = text.indexOf('\n}\n', start)
    expect(start).toBeGreaterThan(-1)
    return [...text.slice(start, end).matchAll(new RegExp(String.raw`^ {2}${NAME}:`, 'gm'))].map((match) => match[1]!)
  }
  return { Asks: part('Asks'), Reads: part('Reads'), Says: part('Says'), Tells: part('Tells') }
})()

/** Each channel's name some code writes, as a string. */
const channelsIn = (code: string) => [...code.matchAll(/['"`](althar:[\w-]+)['"`]/g)].map((match) => match[1]!)

/** The channels code puts in calls matching `call`, whose last group is the channel's name. */
const calledIn = (code: string, ...calls: ReadonlyArray<string>) =>
  new Set(calls.flatMap((call) => [...code.matchAll(new RegExp(call, 'g'))].map((match) => match.at(-1)!)))

const main = filesIn('main')
const preload = filesIn('preload')

describe('the channels between the window and the main process', () => {
  it('are each named once in their part', () => {
    for (const part of Object.values(named)) expect(new Set(part).size).toBe(part.length)
    expect(named.Asks.length + named.Says.length + named.Tells.length).toBeGreaterThan(100)
  })

  it('are reached only through the two ends', () => {
    for (const path of main.filter((one) => one !== 'main/ipc/ipc.ts'))
      expect(read(path), path).not.toMatch(
        /\bipcMain\b|\.send\(|\.sendToFrame\(|\.postMessage\(\s*['"`]althar:|\b\w*[eE]vent\.reply\(|\.ipc\b/,
      )
    // The preload hands the page its port with the page's own postMessage, which is no channel to main.
    for (const path of preload.filter((one) => one !== 'preload/ipc.ts'))
      expect(read(path), path).not.toMatch(/\bipcRenderer\b|\.send\(|\.sendSync\(|\.sendTo\(|\.sendToHost\(|\.invoke\(/)
    // A channel's name made as it runs is one no type can hold to its entry.
    for (const path of [...main, ...preload]) expect(read(path), path).not.toMatch(/`althar:[\w-]*\$\{|['"`]althar:[\w-]*['"`]\s*\+/)
    // The window and what runs in a page's own world reach main only through the preload.
    for (const path of [...filesIn('renderer'), ...filesIn('overlay')])
      expect(read(path), path).not.toMatch(/from\s*['"]electron['"]|(?:require|import)\(\s*['"]electron['"]\s*\)/)
  })

  it('are only those it names, on either side', () => {
    const all = new Set([...named.Asks, ...named.Reads, ...named.Says, ...named.Tells])
    for (const path of [...main, ...preload])
      for (const channel of channelsIn(read(path))) expect(all, `${path}: ${channel}`).toContain(channel)
  })

  it('are each used on both sides, each in its own direction', () => {
    const bridge = preload.map(read).join('\n')
    const asked = calledIn(bridge, String.raw`\bask\(\s*${NAME}`)
    const readAtOnce = calledIn(bridge, String.raw`\baskNow\(\s*${NAME}`)
    const said = calledIn(bridge, String.raw`\bsay\(\s*${NAME}`)
    const listened = calledIn(bridge, String.raw`\bhear\(\s*${NAME}`)
    const host = main.map(read).join('\n')
    // Computer use's own window answers through `handle` (computer/ipc.ts), and workers' setup tells every window through `tellWindows`.
    const answered = calledIn(host, String.raw`\b(?:answer|handle)\(\s*${NAME}`, String.raw`\banswerLocal\(\s*[\w.]+,\s*${NAME}`)
    const answeredNow = calledIn(host, String.raw`\banswerNow\(\s*${NAME}`)
    const heard = calledIn(host, String.raw`\b(?:hear|hearOnce)\(\s*${NAME}`)
    const told = calledIn(host, String.raw`\btell\([^;'"\`]*?,\s*${NAME}`, String.raw`\btellWindows\(\s*${NAME}`)
    if (/\bhandPort\(/.test(host)) told.add('althar:port')
    for (const channel of named.Asks) {
      expect(asked, `the preload asks ${channel}`).toContain(channel)
      expect(answered, `main answers ${channel}`).toContain(channel)
    }
    for (const channel of named.Reads) {
      expect(readAtOnce, `the preload reads ${channel}`).toContain(channel)
      expect(answeredNow, `main answers ${channel} at once`).toContain(channel)
    }
    for (const channel of named.Says) {
      expect(said, `the preload says ${channel}`).toContain(channel)
      expect(heard, `main hears ${channel}`).toContain(channel)
    }
    for (const channel of named.Tells) {
      expect(listened, `the preload hears ${channel}`).toContain(channel)
      expect(told, `main tells ${channel}`).toContain(channel)
    }
    // And nothing either side asks, says, answers, hears or tells goes the wrong way.
    for (const [calls, part] of [
      [asked, named.Asks],
      [answered, named.Asks],
      [readAtOnce, named.Reads],
      [answeredNow, named.Reads],
      [said, named.Says],
      [heard, named.Says],
      [listened, named.Tells],
      [told, named.Tells],
    ] as const)
      for (const channel of calls) expect(part).toContain(channel)
  })
})
