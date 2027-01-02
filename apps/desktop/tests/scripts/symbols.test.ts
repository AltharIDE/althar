import { expect, test } from 'vite-plus/test'

import { named, placesIn, startsAt } from '../../../native/scripts/package/symbols'

/* A packaged native crash's stack, named from its build's symbols. What looks a place up is llvm-symbolizer, tried as it is packaged. */

const REPORT = `panic: called \`Option::unwrap()\` on a \`None\` value
    at althar+0x1A2B3C
    at libc.so.6+0x2a1ca
    at althar+0x1a2b3c
{"filename":"Althar.exe+0x99","function":"?"} althar-web-helper+0x44`

test('finds the places in Althar’s own program, by each name it has, and none in another’s', () => {
  expect(placesIn(REPORT)).toEqual(['1a2b3c', '99'])
})

test('names each place where it stands, and leaves one that isn’t known as it was', () => {
  const said = named(REPORT, new Map([['1a2b3c', 'althar_window::open (src/window.rs:12)']]))
  expect(said.split('\n').slice(1)).toEqual([
    '    at althar+0x1A2B3C althar_window::open (src/window.rs:12)',
    '    at libc.so.6+0x2a1ca',
    '    at althar+0x1a2b3c althar_window::open (src/window.rs:12)',
    '{"filename":"Althar.exe+0x99","function":"?"} althar-web-helper+0x44',
  ])
})

test('counts a Mac’s places from where its programs begin, and the others’ from nothing', () => {
  expect(startsAt(Uint8Array.of(0xcf, 0xfa, 0xed, 0xfe))).toBe(0x1_0000_0000)
  expect([startsAt(Uint8Array.of(0x7f, 0x45, 0x4c, 0x46)), startsAt(Uint8Array.of(0x4d, 0x5a))]).toEqual([0, 0])
})
