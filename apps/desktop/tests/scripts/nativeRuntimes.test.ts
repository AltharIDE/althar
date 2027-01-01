import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from 'vite-plus/test'

import { APP_IDS, assertApart, builtApart, carriedIn, idsIn, lacking, reached } from '../../../native/scripts/package/runtimes'

/* Which runtime the native app's packages carry, and what the one in Rust is built with (apps/native/scripts/package/runtimes.ts). */

test('a package carries the runtime in Rust unless its build is asked for another, by a name it knows', () => {
  expect([{}, { ALTHAR_PACKAGE_RUNTIME: '' }].map(carriedIn)).toEqual(['rust', 'rust'])
  expect(['node', 'both', 'rust'].map((asked) => carriedIn({ ALTHAR_PACKAGE_RUNTIME: asked }))).toEqual(['node', 'both', 'rust'])
  expect(() => carriedIn({ ALTHAR_PACKAGE_RUNTIME: 'Rust' })).toThrow('ALTHAR_PACKAGE_RUNTIME is one of node, both, rust, not Rust.')
})

test('a package told its runtimes were built apart stops before it builds where one isn’t there, or is where it empties', () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-apart-'))
  const [out, apart, inside] = [join(root, 'out'), join(root, 'out-of-it'), join(root, 'out', 'runtimes-apart')]
  const both = ['arm64', 'x64']
  try {
    for (const folder of [apart, inside]) mkdirSync(folder, { recursive: true })
    for (const arch of both) writeFileSync(builtApart(inside, arch), '')
    writeFileSync(builtApart(apart, 'arm64'), '')
    expect(() => assertApart({ ALTHAR_RUNTIMES: inside }, both, out)).toThrow('which a package empties as it starts')
    expect(() => assertApart({ ALTHAR_RUNTIMES: out }, both, out)).toThrow('which a package empties as it starts')
    expect(() => assertApart({ ALTHAR_RUNTIMES: apart }, both, out)).toThrow(`No runtime for x64 in ${apart}`)
    // None was built apart, or the package carries none.
    assertApart({ ALTHAR_RUNTIMES: '' }, both, out)
    assertApart({ ALTHAR_RUNTIMES: apart, ALTHAR_PACKAGE_RUNTIME: 'node' }, both, out)
    writeFileSync(builtApart(apart, 'x64'), '')
    assertApart({ ALTHAR_RUNTIMES: apart }, both, out)
  } finally {
    rmSync(root, { recursive: true, force: true })
  }
})

test('a build says each id of Althar’s own apps it isn’t given', () => {
  const all = Object.fromEntries(Object.keys(APP_IDS).map((name) => [name, 'made-up-for-a-test']))
  expect(lacking(all)).toEqual([])
  expect(lacking({ ...all, ALTHAR_LINEAR_CLIENT_ID: '' })).toEqual([
    'The runtime in Rust is built without ALTHAR_LINEAR_CLIENT_ID: it has no Linear’s sign-in in the browser.'.replace('’', "'"),
  ])
  expect(lacking({})).toHaveLength(5)
})

test('the runtime in Rust is built with the ids of Althar’s own apps, and nothing else it was near', () => {
  const given = { ALTHAR_GITHUB_APP: 'made-up-for-a-test', ALTHAR_COPILOT_CLIENT_ID: 'another', ALTHAR_POSTHOG_KEY: 'not-its' }
  const kept = idsIn(given)
  expect(kept).toMatchObject({ ALTHAR_GITHUB_APP: 'made-up-for-a-test', ALTHAR_COPILOT_CLIENT_ID: 'another', ALTHAR_LINEAR_CLIENT_ID: '' })
  expect(Object.keys(kept)).toHaveLength(6)
})

test('what ships without the bundle is what the other processes load, however they name it', () => {
  const dist = mkdtempSync(join(tmpdir(), 'althar-reached-'))
  const files = {
    'speech/speech.js': 'import{a}from"../assets/shared-1.js";import "node:fs"',
    'runtime/agents.js': 'const b=await import(`../assets/late-2.js`);const said=\'from "./nowhere.js"\'',
    'assets/shared-1.js': 'export*from"./inner-3.js"',
    'assets/inner-3.js': 'import"../assets/shared-1.js"',
    'assets/late-2.js': '',
    'assets/bundles-4.js': 'import"./shared-1.js"',
  }
  try {
    for (const [name, text] of Object.entries(files)) {
      mkdirSync(join(dist, name, '..'), { recursive: true })
      writeFileSync(join(dist, name), text)
    }
    const kept = reached(dist, ['speech/speech.js', 'runtime/agents.js'])
    expect([...kept].toSorted()).toEqual(
      Object.keys(files)
        .filter((name) => name !== 'assets/bundles-4.js')
        .toSorted(),
    )
  } finally {
    rmSync(dist, { recursive: true, force: true })
  }
})
