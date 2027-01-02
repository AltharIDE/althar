import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

/*
 * Vectors: what the TypeScript answers, kept as JSON for the Rust that replaces it to answer the same
 * (docs/plans/native/runtime.md, 4c). A test records each case with `vector(name, input, output)`, then `kept()`: with
 * `ALTHAR_WRITE_VECTORS=1` that writes the file; otherwise it fails where the file isn't what the TypeScript answers
 * now, so neither side changes alone. The file holds one case a line, `{"name","input","output"}`, in the order they
 * were recorded, so a change to one shows as that line.
 */

export interface Vectors {
  /** Records a case: its name, unique in the file, what it was asked and what it answered. */
  readonly vector: (name: string, input: unknown, output: unknown) => void
  /** Writes the file under `ALTHAR_WRITE_VECTORS=1`; else throws where it holds anything else than the cases recorded. */
  readonly kept: () => void
}

/** The cases as the file holds them. */
const written = (cases: ReadonlyArray<{ readonly name: string; readonly input: unknown; readonly output: unknown }>) =>
  `[\n${cases.map((one) => JSON.stringify(one)).join(',\n')}\n]\n`

/** Where two files first differ, each in its own words: what a machine of another kind answered can't be seen from here. */
const differ = (was: string, now: string) => {
  const [before, after] = [was.split('\n'), now.split('\n')]
  const line = before.findIndex((one, at) => one !== after[at])
  const [one = '', other = ''] = [before[line === -1 ? before.length : line], after[line === -1 ? before.length : line]]
  let at = 0
  while (at < one.length && one[at] === other[at]) at += 1
  const said = (text: string) => text.slice(Math.max(0, at - 80), at + 80)
  return `${one.slice(0, 80)}\n  was: ${said(one)}\n  now: ${said(other)}`
}

/** Vectors kept in `file`, by its path or its URL. */
export const vectors = (file: string | URL, env: NodeJS.ProcessEnv = process.env): Vectors => {
  const path = typeof file === 'string' ? file : fileURLToPath(file)
  const cases: Array<{ readonly name: string; readonly input: unknown; readonly output: unknown }> = []
  const names = new Set<string>()
  return {
    vector: (name, input, output) => {
      if (names.has(name)) throw new Error(`Two vectors are named ${name}.`)
      names.add(name)
      // Through JSON and back, so what is compared is what the file holds: no undefined, no -0.
      cases.push(JSON.parse(JSON.stringify({ name, input, output })) as (typeof cases)[number])
    },
    kept: () => {
      const now = written(cases)
      if (env.ALTHAR_WRITE_VECTORS === '1') {
        mkdirSync(dirname(path), { recursive: true })
        writeFileSync(path, now)
        return
      }
      let was: string
      try {
        was = readFileSync(path, 'utf8')
      } catch {
        throw new Error(`${path} isn't there: write it with ALTHAR_WRITE_VECTORS=1.`)
      }
      if (was !== now)
        throw new Error(
          `${path} isn't what the TypeScript answers now: write it again with ALTHAR_WRITE_VECTORS=1, and make the Rust answer the same. First, ${differ(was, now)}`,
        )
    },
  }
}
