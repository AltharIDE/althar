#!/usr/bin/env bun
/**
 * The linker of the app that ships (scripts/package/program.ts): the system's own, told to lay the functions the app
 * runs from its start side by side.
 *
 * A program's code is read in by the page, and the system maps those around it too, so a few functions here and there
 * hold nearly all of it in memory. functions.txt lists those that ran (record.ts); here they are found among what is
 * linked and named to the linker, in the list's order. One that is new is left where it was, and
 * a build that has lost half of the list fails.
 */
import { spawnSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { holdsOf, keep } from './holds.ts'
import { keyOf } from './names.ts'

const mac = process.platform === 'darwin'
const args = process.argv.slice(2)

const said = args.flatMap((arg) => (arg.startsWith('@') ? readFileSync(arg.slice(1), 'utf8').split(/\r?\n/) : [arg]))
const linked = said.filter((arg) => arg.endsWith('.o') || arg.endsWith('.rlib'))
// It ends badly over an archive's part that is no object, Rust's own metadata, having named all the others.
const { stdout } = spawnSync('nm', [...(mac ? ['-Uj'] : ['--defined-only', '--format=just-symbols']), ...linked], {
  encoding: 'utf8',
  maxBuffer: 2 ** 31,
  stdio: ['ignore', 'pipe', 'ignore'],
})

const places = new Map(
  readFileSync(join(import.meta.dirname, 'functions.txt'), 'utf8')
    .split('\n')
    .filter((line) => line !== '' && !line.startsWith('#'))
    .map((key, place) => [key, place]),
)
const found = [...new Set(stdout.split('\n'))].flatMap((symbol) => {
  const place = places.get(keyOf(mac ? symbol.replace(/^_/, '') : symbol))
  return place === undefined ? [] : [{ symbol, place }]
})
const there = new Set(found.map(({ place }) => place))
const met = there.size
// Cargo shows it as a warning of the build, so each says how much of the list still holds.
console.error(`Side by side: ${found.length} functions, for ${met} of the ${places.size} listed.`)
if (met < places.size / 2) throw new Error('Less than half of functions.txt is in what is linked: record it anew, `bun run order`.')

const order = join(process.env.TMPDIR ?? tmpdir(), `althar-order-${process.pid}.txt`)
writeFileSync(
  order,
  `${found
    .toSorted((a, b) => a.place - b.place)
    .map(({ symbol }) => symbol)
    .join('\n')}\n`,
)
const asked = mac
  ? [`-Wl,-order_file,${order}`]
  : [
      `-Wl,--symbol-ordering-file=${order}`,
      // Nor `-z pack-relative-relocs`, which lists the addresses put right at start in a few KB where they take 4.8 MB: only
      // glibc 2.36 reads that list, and on Ubuntu 22.04 and RHEL 9 nothing started (package/needs.ts).
      '-Wl,--no-warn-symbol-ordering',
    ]
const { status } = spawnSync('cc', [...args, ...asked], { stdio: 'inherit' })
const program = said[said.lastIndexOf('-o') + 1]
if (status === 0 && program !== undefined && said.includes('-o')) keep(program, holdsOf(places.size, there))
process.exit(status ?? 1)
