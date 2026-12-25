/*
 * Writes the lists of words the native app breaks lines by in Thai, Lao, Khmer and Burmese, which put no space between
 * words (crates/kit/src/text/words.rs): those Electron's own ICU breaks them by, out of its icudtl.dat, so that both apps
 * have the same words. Run again when Electron moves.
 *
 *   bun apps/native/scripts/breaks.ts           writes crates/kit/assets/breaks/<script>.trie
 *   bun apps/native/scripts/breaks.ts --check   writes nothing, and fails where those files are stale
 *
 * Each is ICU's `BytesTrie` as it lies in the list's file, without the headers. The other words ICU has, of Chinese and
 * Japanese (2 MB), break no line.
 */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join } from 'node:path'

const electron = createRequire(join(import.meta.dirname, '../../desktop/package.json'))('electron') as string
const FOLDER = join(import.meta.dirname, '../crates/kit/assets/breaks')

/** Where each script's letters start, which its list counts them from, as words.rs has it. */
const LISTS = { thai: 0x0e00, lao: 0x0e80, khmer: 0x1780, burmese: 0x1000 } as const

const data = readFileSync(
  process.platform === 'darwin'
    ? join(dirname(electron), '../Frameworks/Electron Framework.framework/Resources/icudtl.dat')
    : join(dirname(electron), 'icudtl.dat'),
)

/** The part of ICU's data named `name`: a table of names and places after the header, both counted from the table. */
const part = (name: string): Buffer => {
  const table = data.readUInt16LE(0)
  const count = data.readUInt32LE(table)
  const place = (at: number) => table + data.readUInt32LE(table + 8 + at * 8)
  for (let at = 0; at < count; at++) {
    const starts = table + data.readUInt32LE(table + 4 + at * 8)
    if (data.toString('latin1', starts, data.indexOf(0, starts)).endsWith(name))
      return data.subarray(place(at), at + 1 < count ? place(at + 1) : data.length)
  }
  throw new Error(`Electron's ICU has no ${name}`)
}

const stale = Object.entries(LISTS).filter(([script, base]) => {
  const list = part(`/brkitr/${script}dict.dict`)
  const header = list.readUInt16LE(0)
  const index = (at: number) => list.readInt32LE(header + at * 4)
  // 0x1000000: each letter is a byte, its distance from the rest.
  if (index(4) !== 0 || index(5) !== 0x1000000 + base) throw new Error(`Electron's list of ${script} is written another way`)
  const trie = list.subarray(header + index(0), header + index(3))
  const file = join(FOLDER, `${script}.trie`)
  if (existsSync(file) && readFileSync(file).equals(trie)) return false
  if (!process.argv.includes('--check')) {
    mkdirSync(FOLDER, { recursive: true })
    writeFileSync(file, trie)
  }
  return true
})
const names = stale.map(([script]) => script).join(', ')
if (process.argv.includes('--check')) {
  if (stale.length > 0) {
    process.stderr.write(`Stale: ${names}. Run \`bun run breaks\` in apps/native.\n`)
    process.exit(1)
  }
} else process.stdout.write(stale.length === 0 ? 'Nothing changed.\n' : `Wrote ${names}.\n`)
