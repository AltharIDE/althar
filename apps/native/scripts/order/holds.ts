/**
 * How much of functions.txt a program linked with it still has (ordered.ts), kept by the program's own contents, for what
 * measures that program to say (conformance/budget). A function gone from it was renamed, moved or taken out, and what is
 * there instead is where the linker puts it: the more are gone, the more of the program's pages come into memory.
 */
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

/** The list has functions in the order they first run, and not how often: the first of them are those of every launch. */
export const FIRST = 5_000

/**
 * The share gone from which the list is to be recorded again. On 24 December 6.8% gone, nine hours of changes, held 21 MB on
 * a long thread, some 3 MB for each hundredth.
 */
const AGED = 0.03

export interface Holds {
  readonly listed: number
  readonly gone: number
  /** Of the first [`FIRST`] listed. */
  readonly goneFirst: number
}

/** What is gone of a list of `listed` functions, of which those at the places `met` are there. */
export const holdsOf = (listed: number, met: ReadonlySet<number>): Holds => ({
  listed,
  gone: listed - met.size,
  goneFirst: Math.min(FIRST, listed) - [...met].filter((place) => place < FIRST).length,
})

const KEPT = join(import.meta.dirname, '../../conformance/out/order/linked.json')
const contents = (program: string) => createHash('sha256').update(readFileSync(program)).digest('hex')

/** Keeps what the program just linked holds of the list. */
export const keep = (program: string, holds: Holds) => {
  mkdirSync(dirname(KEPT), { recursive: true })
  writeFileSync(KEPT, `${JSON.stringify({ program: contents(program), holds })}\n`)
}

/** What a program holds of the list it was linked with; none where it isn't the last one linked with one here. */
export const heldBy = (program: string): Holds | undefined => {
  if (!existsSync(KEPT) || !existsSync(program)) return undefined
  const kept = JSON.parse(readFileSync(KEPT, 'utf8')) as { readonly program: string; readonly holds: Holds }
  return kept.program === contents(program) ? kept.holds : undefined
}

const count = (value: number) => value.toLocaleString('en')

/** A line for whoever reads the program's `file` pages, with what to do once the list has aged. */
export const saidOf = ({ listed, gone, goneFirst }: Holds): string => {
  const share = gone / listed
  return [
    `of the program’s order (scripts/order/functions.txt), ${count(gone)} of ${count(listed)} functions are gone (${(share * 100).toFixed(1)}%), ${count(goneFirst)} of the ${count(Math.min(FIRST, listed))} that run first`,
    ...(share > AGED ? [`WARNING: over ${AGED * 100}%, so \`file\` is larger than it need be: record it again, \`bun run order\``] : []),
  ].join('. ')
}
