import { assertGlibc } from '../../native/scripts/package/needs.ts'

/*
 * Holds each program named to the oldest C library a server may have (the README's), for one that a release carries as it was
 * built, as the native worker is:
 *
 *   node scripts/glibc.ts <program> [...]
 */
const programs = process.argv.slice(2)
if (programs.length === 0) throw new Error('Name the programs to hold to the oldest C library.')
for (const program of programs) assertGlibc(program)
