import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

/*
 * The names behind a packaged Althar's crash. The app ships without its symbols, so a panic's stack says each place by how far into
 * the program it is (`althar+0x1a2b3c`, crates/shell/src/diagnostics/crashes.rs). Packaging keeps that very build's symbols beside the
 * packages, in out/symbols, one file for each system and processor: no other build's fit, not even the same commit's. They go in no
 * package; a release keeps them as a file of its own.
 *
 *   node scripts/package/symbols.ts <the build's symbols> < report.txt     # the report, each place named
 *
 * It needs LLVM's `llvm-symbolizer`, on the PATH or named by LLVM_SYMBOLIZER.
 */

/** What has cargo keep them, for all that ships: functions, files and lines, and nothing of values. */
export const SYMBOLS_ENV: Readonly<Record<string, string>> = {
  CARGO_PROFILE_DIST_DEBUG: 'line-tables-only',
  // Apart from the program: a .dSYM on a Mac and a .pdb on Windows. On Linux they are taken out of it here.
  ...(process.platform === 'linux' ? { CARGO_PROFILE_DIST_STRIP: 'none' } : { CARGO_PROFILE_DIST_SPLIT_DEBUGINFO: 'packed' }),
}

/** Keeps the symbols of the program cargo built into `programs`, in `folder` under a build's own name; their file. */
export const keepSymbols = (programs: string, folder: string, build: string): string => {
  mkdirSync(folder, { recursive: true })
  if (process.platform === 'linux') {
    const kept = join(folder, `${build}.debug`)
    execFileSync('objcopy', ['--only-keep-debug', '--compress-debug-sections=zlib', join(programs, 'althar-native'), kept])
    return kept
  }
  const mac = process.platform === 'darwin'
  const made = mac ? 'althar-native.dSYM/Contents/Resources/DWARF/althar-native' : 'althar_native.pdb'
  const kept = join(folder, `${build}.${mac ? 'dwarf' : 'pdb'}`)
  copyFileSync(join(programs, made), kept)
  return kept
}

/** Takes a Linux program's symbols out of it, as it ships. */
export const stripped = (program: string) => execFileSync('strip', ['--strip-all', program])

/** A place in Althar's own program, by any name it goes by: the package's, or cargo's. */
const PLACE = /\b(?:althar|althar-native)(?:\.exe)?\+0x([0-9a-f]+)/gi

/** The places in a report, each once. */
export const placesIn = (report: string): ReadonlyArray<string> => [
  ...new Set([...report.matchAll(PLACE)].map(([, offset = '']) => offset.toLowerCase())),
]

/** The report with each place followed by its names, the innermost first where one was built into another. */
export const named = (report: string, names: ReadonlyMap<string, string>): string =>
  report.replaceAll(PLACE, (place, offset: string) => {
    const name = names.get(offset.toLowerCase())
    return name === undefined ? place : `${place} ${name}`
  })

interface Symbolized {
  readonly Address: string
  readonly Symbol?: ReadonlyArray<{ readonly FunctionName: string; readonly FileName: string; readonly Line: number }>
}

/** What each place is, by its offset in the program. */
const namesOf = (symbols: string, offsets: ReadonlyArray<string>): ReadonlyMap<string, string> => {
  if (offsets.length === 0) return new Map()
  // A stack holds where each call goes back to: the call itself is just before.
  const input = offsets.map((offset) => `0x${(Number.parseInt(offset, 16) - 1).toString(16)}`).join('\n')
  const args = [`--obj=${symbols}`, '--relative-address', '--demangle', '--inlines', '--output-style=JSON']
  const answered = execFileSync(process.env.LLVM_SYMBOLIZER ?? 'llvm-symbolizer', args, { input, encoding: 'utf8', maxBuffer: 1 << 28 })
  const said = answered
    .split('\n')
    .filter((line) => line.trim() !== '')
    .flatMap((line) => JSON.parse(line) as Symbolized | ReadonlyArray<Symbolized>)
  return new Map(
    offsets.flatMap((offset, at) => {
      const known = (said[at]?.Symbol ?? []).filter(({ FunctionName }) => FunctionName !== '')
      return known.length === 0
        ? []
        : [[offset, known.map(({ FunctionName, FileName, Line }) => `${FunctionName} (${FileName}:${Line})`).join(' in ')] as const]
    }),
  )
}

/** Fails unless some of Althar's own functions, by file and line, are found across the program. */
export const assertNames = (symbols: string, program: string): void => {
  const step = Math.floor(statSync(program).size / 2000)
  const offsets = Array.from({ length: 2000 }, (_, at) => ((at + 1) * step).toString(16))
  const ours = [...namesOf(symbols, offsets).values()].filter((name) => /\balthar_\w+::.*\.rs:\d+/.test(name))
  if (ours.length === 0) throw new Error(`${symbols} names no function of Althar's.`)
  process.stdout.write(`${symbols} names ${ours.length} of 2000 places as Althar's own, such as ${ours[0]}\n`)
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [symbols] = process.argv.slice(2)
  if (symbols === undefined) throw new Error('Say which build’s symbols: node scripts/package/symbols.ts <symbols> < report.txt')
  const report = readFileSync(0, 'utf8')
  process.stdout.write(named(report, namesOf(symbols, placesIn(report))))
}
