import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, relative } from 'node:path'

import { expect, test } from 'vitest'

import { bundled, licencesOf, needed, npmNotice, others, written } from '../../scripts/notices'

test('of the licences a package offers, one that may ship is gone by, and all it joins', () => {
  expect(licencesOf('Apache-2.0 OR MIT')).toEqual(['MIT'])
  expect(licencesOf('MIT/Apache-2.0')).toEqual(['MIT'])
  expect(licencesOf('GPL-3.0-or-later OR MPL-2.0')).toEqual(['MPL-2.0'])
  expect(licencesOf('(MIT OR Apache-2.0) AND Unicode-3.0')).toEqual(['MIT', 'Unicode-3.0'])
  expect(licencesOf('Apache-2.0 WITH LLVM-exception OR GPL-2.0')).toEqual(['Apache-2.0'])
})

test('one that may not ship is refused, alone or joined to one that may, and so is one with none', () => {
  for (const expression of ['GPL-3.0-only', 'AGPL-3.0', 'MIT AND GPL-2.0', 'SEE LICENSE IN README.md', '', 'MIT OR', '(MIT'])
    expect(licencesOf(expression), expression).toBeUndefined()
})

test('what shares its words is named over them once, with where its source is where that is asked', () => {
  const file = written([
    { name: 'b', version: '1.0.0', license: 'MIT', text: 'As is.\r\n' },
    { name: 'a', version: '2.0.0', license: 'MIT', text: 'As is.' },
    { name: 'a', version: '2.0.0', license: 'MIT', text: 'As is.' },
    { name: 'c', version: '', license: 'MPL-2.0', text: 'Its source is there.', source: 'https://example.com/c' },
  ])
  expect(file.match(/As is\./g)).toHaveLength(1)
  expect(file).toContain('a 2.0.0 (MIT)\nb 1.0.0 (MIT)\n\nAs is.\n')
  expect(file).toContain('c (MPL-2.0)\n  Its source: https://example.com/c\n')
})

test('every npm package the app installs has a licence that may ship, and words to go with it', () => {
  const packages = needed()
  expect(packages.length).toBeGreaterThan(100)
  for (const notice of [...packages.map(npmNotice), ...others()]) expect(notice.text.trim(), notice.name).not.toBe('')
})

test('what is in a bundle is named by its map, and a script of any size with none is refused', () => {
  const dist = mkdtempSync(join(tmpdir(), 'althar-notices-'))
  const effect = dirname(createRequire(import.meta.url).resolve('effect/package.json'))
  mkdirSync(join(dist, 'main'))
  writeFileSync(join(dist, 'main/main.js'), 'main()')
  const sources = [relative(join(dist, 'main'), join(effect, 'src/Effect.ts')), '../../src/main/boot.ts', null]
  writeFileSync(join(dist, 'main/main.js.map'), JSON.stringify({ sources }))
  expect(bundled([dist]).map((folder) => npmNotice(folder).name)).toEqual(['effect'])
  // The few lines a bundler splits off have none.
  writeFileSync(join(dist, 'main/glue.js'), 'glue()')
  expect(bundled([dist])).toHaveLength(1)
  writeFileSync(join(dist, 'main/large.js'), 'large()\n'.repeat(1000))
  expect(() => bundled([dist])).toThrow('main/large.js has no map')
})
