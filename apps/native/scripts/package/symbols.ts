import { execFileSync, spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

/*
 * The names behind a packaged Althar's crash. The app ships without its symbols, so a panic's stack says each place by how far into
 * the program it is (`althar+0x1a2b3c`, crates/shell/src/diagnostics/crashes.rs). Packaging keeps that very build's symbols beside the
 * packages, in out/symbols, for each system and processor: no other build's fit, not even the same commit's. On Windows they are given
 * by the program beside them, `althar-native.exe`. They go in no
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
  if (process.platform === 'darwin') {
    const kept = join(folder, `${build}.dwarf`)
    // Cargo names the bundle after the program, and leaves the one file in it the name it was linked by, a hash at its end.
    const held = join(programs, 'althar-native.dSYM/Contents/Resources/DWARF')
    const [made, ...others] = readdirSync(held)
    if (made === undefined || others.length > 0)
      throw new Error(`${held} holds ${[made, ...others].join(', ') || 'nothing'}, not one program's symbols.`)
    copyFileSync(join(held, made), kept)
    return kept
  }
  // Windows' are read through the program they are of, which names them: both, in a folder of their own.
  const both = join(folder, build)
  mkdirSync(both, { recursive: true })
  copyFileSync(join(programs, 'althar_native.pdb'), join(both, 'althar_native.pdb'))
  copyFileSync(join(programs, 'althar-native.exe'), join(both, 'althar-native.exe'))
  return join(both, 'althar-native.exe')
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

/**
 * Where a program says it begins, which its places are counted from. A Mac's says 4 GB on, and LLVM leaves adding it to who asks;
 * Windows' it adds itself, and Linux's is 0. Told by the symbols' own first bytes, so a report is named on any computer.
 */
export const startsAt = (symbols: Uint8Array): number =>
  symbols[0] === 0xcf && symbols[1] === 0xfa && symbols[2] === 0xed && symbols[3] === 0xfe ? 0x1_0000_0000 : 0

/** What each place is, by its offset in the program. */
const namesOf = (symbols: string, offsets: ReadonlyArray<string>): ReadonlyMap<string, string> => {
  if (offsets.length === 0) return new Map()
  // A stack holds where each call goes back to: the call itself is just before.
  const start = startsAt(readFileSync(symbols).subarray(0, 4))
  const input = offsets.map((offset) => `0x${(start + Number.parseInt(offset, 16) - 1).toString(16)}`).join('\n')
  const args = [`--obj=${symbols}`, '--relative-address', '--demangle', '--inlines', '--output-style=JSON']
  const program = process.env.LLVM_SYMBOLIZER ?? 'llvm-symbolizer'
  const ran = spawnSync(program, args, { input, encoding: 'utf8', maxBuffer: 1 << 28 })
  if (ran.status !== 0) {
    const said = `${ran.error?.message ?? ''} ${ran.stderr ?? ''} ${(ran.stdout ?? '').slice(0, 500)}`.trim()
    throw new Error(`${program} ${args.join(' ')} ended with ${ran.status ?? ran.signal ?? 'nothing'}: ${said}`)
  }
  const answered = ran.stdout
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
  const names = [...namesOf(symbols, offsets).values()]
  const ours = names.filter((name) => /\balthar_\w+::.*\.rs:\d+/.test(name))
  if (ours.length === 0)
    throw new Error(
      `${symbols} (${statSync(symbols).size} bytes) names no function of Althar's: of 2000 places it names ${names.length}` +
        `${names.length === 0 ? '' : `, such as ${names.slice(0, 5).join('; ')}`}.`,
    )
  process.stdout.write(`${symbols} names ${ours.length} of 2000 places as Althar's own, such as ${ours[0]}\n`)
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [symbols] = process.argv.slice(2)
  if (symbols === undefined) throw new Error('Say which build’s symbols: node scripts/package/symbols.ts <symbols> < report.txt')
  const report = readFileSync(0, 'utf8')
  process.stdout.write(named(report, namesOf(symbols, placesIn(report))))
}
