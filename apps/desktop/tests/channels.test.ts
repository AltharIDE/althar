// @vitest-environment node
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'

import { describe, expect, it } from 'vitest'

/*
 * The channels between the window and the main process are the ones
 * src/channels.ts names, each once (AGENTS.md, "Where a change goes"). The
 * types hold what each carries and answers, where a channel goes through the
 * two ends, main/ipc.ts and preload/ipc.ts; this holds that nothing goes
 * round them, that no other channel is used on either side, and that every
 * one named is used on both.
 */

const src = join(import.meta.dirname, '..', 'src')
const read = (path: string) => readFileSync(join(src, path), 'utf8')

/** The TypeScript files under a folder of src, by their path from src. */
const filesIn = (folder: string): ReadonlyArray<string> =>
  readdirSync(join(src, folder), { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && /\.tsx?$/.test(entry.name))
    .map((entry) => relative(src, join(entry.parentPath, entry.name)).replaceAll('\\', '/'))

/** The channels each part of src/channels.ts names, in the order it names them. */
const named = (() => {
  const text = read('channels.ts')
  const part = (name: string) => {
    const start = text.indexOf(`export interface ${name} {`)
    const end = text.indexOf('\n}\n', start)
    expect(start).toBeGreaterThan(-1)
    return [...text.slice(start, end).matchAll(/^ {2}'(althar:[a-z-]+)':/gm)].map((match) => match[1]!)
  }
  return { Asks: part('Asks'), Says: part('Says'), Tells: part('Tells') }
})()

/** Each channel's name a file writes, as a string. */
const channelsIn = (text: string) => [...text.matchAll(/['"](althar:[a-z-]+)['"]/g)].map((match) => match[1]!)

const main = filesIn('main')
const preload = filesIn('preload')

describe('the channels between the window and the main process', () => {
  it('are each named once in their part', () => {
    for (const part of Object.values(named)) expect(new Set(part).size).toBe(part.length)
    expect(named.Asks.length + named.Says.length + named.Tells.length).toBeGreaterThan(100)
  })

  it('are reached only through the two ends', () => {
    for (const path of main.filter((one) => one !== 'main/ipc.ts'))
      expect(read(path), path).not.toMatch(/\bipcMain\b|\.send\(|\.postMessage\(\s*['"]althar:|\.ipc\b/)
    // The preload hands the page its port with the page's own postMessage, which is no channel to main.
    for (const path of preload.filter((one) => one !== 'preload/ipc.ts')) expect(read(path), path).not.toMatch(/\bipcRenderer\b|\.send\(/)
    // A channel's name made as it runs is one no type can hold to its entry.
    for (const path of [...main, ...preload]) expect(read(path), path).not.toMatch(/`althar:[a-z-]*\$\{/)
    // The window and what runs in a page's own world reach main only through the preload.
    for (const path of [...filesIn('renderer'), ...filesIn('overlay')]) expect(read(path), path).not.toMatch(/from 'electron'/)
  })

  it('are only those it names, on either side', () => {
    const all = new Set([...named.Asks, ...named.Says, ...named.Tells])
    for (const path of [...main, ...preload])
      for (const channel of channelsIn(read(path))) expect(all, `${path}: ${channel}`).toContain(channel)
  })

  it('are each used on both sides', () => {
    const inMain = new Set(main.flatMap((path) => channelsIn(read(path))))
    const bridge = preload.map(read).join('\n')
    const by = (verb: string) =>
      new Set([...bridge.matchAll(new RegExp(`\\b${verb}\\(\\s*'(althar:[a-z-]+)'`, 'g'))].map((match) => match[1]))
    const asked = by('ask')
    const said = by('say')
    const heard = by('hear')
    for (const channel of named.Asks) {
      expect(asked, `the preload asks ${channel}`).toContain(channel)
      expect(inMain, `main answers ${channel}`).toContain(channel)
    }
    for (const channel of named.Says) {
      expect(said, `the preload says ${channel}`).toContain(channel)
      expect(inMain, `main hears ${channel}`).toContain(channel)
    }
    for (const channel of named.Tells) {
      expect(heard, `the preload hears ${channel}`).toContain(channel)
      expect(inMain, `main tells ${channel}`).toContain(channel)
    }
    // And nothing the preload asks, says or hears goes the wrong way.
    for (const channel of asked) expect(named.Asks).toContain(channel)
    for (const channel of said) expect(named.Says).toContain(channel)
    for (const channel of heard) expect(named.Tells).toContain(channel)
  })
})
