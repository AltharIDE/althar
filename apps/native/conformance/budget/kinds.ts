/*
 * What the native app holds by kind, from the kernel's list of its mappings (`budget --maps` keeps it, on Linux): its program's
 * code, what it was written with and what it wrote over, malloc's own heap and each thread's, the threads' stacks, the
 * graphics, the fonts, and the libraries. For finding where memory goes, held to nothing.
 *
 *   bun conformance/budget/kinds.ts <kept .smaps> [another, beside it…]
 */
import { readFileSync } from 'node:fs'
import { basename, dirname } from 'node:path'

interface Mapping {
  readonly from: number
  readonly to: number
  readonly may: string
  readonly name: string
  readonly rss: number
  /** What of it is the process's own copy: written, or never a file's. */
  readonly own: number
}

const mappings = (said: string): ReadonlyArray<Mapping> =>
  said
    .split(/^(?=[0-9a-f]+-[0-9a-f]+ [r-])/m)
    .map((part) => {
      const head = /^([0-9a-f]+)-([0-9a-f]+) (\S{4}) \S+ \S+ \d+[ \t]*(.*)$/m.exec(part)
      const field = (name: string) => Number(new RegExp(`^${name}:\\s+(\\d+) kB`, 'm').exec(part)?.[1] ?? 0) / 1024
      if (head === null) return undefined
      const [, from = '', to = '', may = '', name = ''] = head
      return { from: Number.parseInt(from, 16), to: Number.parseInt(to, 16), may, name, rss: field('Rss'), own: field('Anonymous') }
    })
    .filter((one) => one !== undefined)

/** Where glibc puts a thread's heap: at a whole 64 MB, and what of it isn't used yet kept from use. */
const ARENA = 64 * 1024 * 1024
/** A guard below a thread's stack is a page or a few. */
const GUARD = 64 * 1024

const kindOf = (one: Mapping, before: Mapping | undefined): string => {
  const { name, may } = one
  if (/althar-native/.test(name))
    return may.includes('x') ? 'program: code' : may.includes('w') || one.own > 0 ? 'program: data written' : 'program: constants'
  if (name === '[heap]') return 'malloc: the main heap'
  if (name === '[stack]') return 'stacks'
  if (/^\/memfd:allocation|^\/dmabuf|^\/dev\/(dri|udmabuf)/.test(name)) return 'graphics: textures and buffers'
  if (/SYSV|^\/memfd|^\/dev\/(shm|zero)/.test(name)) return 'shared with the display'
  if (/\/lib(vulkan_lvp|LLVM|gallium|GLX_mesa|EGL_mesa)[^/]*$/.test(name)) return 'graphics: the driver’s files (not held to)'
  if (/\.(ttf|otf|ttc|pfb)$|fontconfig/.test(name)) return 'fonts'
  if (/\.so(\.|$)/.test(name)) return one.own > 0 ? 'libraries: written' : 'libraries: read'
  if (name.startsWith('/')) return 'other files'
  if (name.startsWith('[v')) return 'the kernel’s'
  if (may.includes('x')) return 'graphics: compiled shaders'
  if (one.from % ARENA === 0 || (before !== undefined && before.to === one.from && before.from % ARENA === 0))
    return 'malloc: threads’ heaps'
  if (before !== undefined && before.to === one.from && before.may.startsWith('---') && before.to - before.from <= GUARD) return 'stacks'
  if (before !== undefined && before.to === one.from && /althar-native/.test(before.name)) return 'program: data written'
  return 'mapped on their own (large allocations, the driver’s)'
}

const say = (words: string) => void process.stdout.write(`${words}\n`)

const held = (path: string) => {
  const all = mappings(readFileSync(path, 'utf8'))
  const sums = new Map<string, number>()
  for (const [i, one] of all.entries()) {
    const kind = kindOf(one, all[i - 1])
    sums.set(kind, (sums.get(kind) ?? 0) + one.rss)
  }
  return sums
}

const paths = process.argv.slice(2)
const each = paths.map(held)
const kinds = [...new Set(each.flatMap((one) => [...one.keys()]))].toSorted((a, b) => (each[0]?.get(b) ?? 0) - (each[0]?.get(a) ?? 0))
const cell = (mb: number) => mb.toFixed(1).padStart(12)
say(`${'MiB in memory, by kind'.padEnd(56)}${paths.map((path) => `${basename(dirname(path))}`.slice(-11).padStart(12)).join('')}`)
for (const kind of kinds) say(`${kind.padEnd(56)}${each.map((one) => cell(one.get(kind) ?? 0)).join('')}`)
say(`${'in all'.padEnd(56)}${each.map((one) => cell([...one.values()].reduce((sum, mb) => sum + mb, 0))).join('')}`)
