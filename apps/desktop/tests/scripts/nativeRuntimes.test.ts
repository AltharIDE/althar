import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from 'vite-plus/test'

import { APP_IDS, carriedIn, idsIn, lacking, reached } from '../../../native/scripts/package/runtimes'

/* Which runtime the native app's packages carry, and what the one in Rust is built with (apps/native/scripts/package/runtimes.ts). */

test('a package carries the TypeScript runtime unless its build is asked for another, by a name it knows', () => {
  expect([{}, { ALTHAR_PACKAGE_RUNTIME: '' }].map(carriedIn)).toEqual(['node', 'node'])
  expect(['node', 'both', 'rust'].map((asked) => carriedIn({ ALTHAR_PACKAGE_RUNTIME: asked }))).toEqual(['node', 'both', 'rust'])
  expect(() => carriedIn({ ALTHAR_PACKAGE_RUNTIME: 'Rust' })).toThrow('ALTHAR_PACKAGE_RUNTIME is one of node, both, rust, not Rust.')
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
