import { deepEqual, equal, match, ok } from 'node:assert/strict'
import { test } from 'node:test'

import { licencesOf, written } from '../../desktop/scripts/notices.ts'
import { wrongs } from '../scripts/package/notices.ts'

test('of the licences a package offers, one that may ship is gone by, and all it joins', () => {
  deepEqual(licencesOf('Apache-2.0 OR MIT'), ['MIT'])
  deepEqual(licencesOf('MIT/Apache-2.0'), ['MIT'])
  deepEqual(licencesOf('GPL-3.0-or-later OR MPL-2.0'), ['MPL-2.0'])
  deepEqual(licencesOf('(MIT OR Apache-2.0) AND Unicode-3.0'), ['MIT', 'Unicode-3.0'])
  deepEqual(licencesOf('Apache-2.0 WITH LLVM-exception OR GPL-2.0'), ['Apache-2.0'])
})

test('one that may not ship is refused, alone or joined to one that may, and so is one with none', () => {
  for (const expression of ['GPL-3.0-only', 'AGPL-3.0', 'MIT AND GPL-2.0', 'SEE LICENSE IN README.md', '', 'MIT OR', '(MIT'])
    equal(licencesOf(expression), undefined, expression)
})

test('what shares its words is named over them once, with where its source is where that is asked', () => {
  const file = written([
    { name: 'b', version: '1.0.0', license: 'MIT', text: 'As is.\r\n' },
    { name: 'a', version: '2.0.0', license: 'MIT', text: 'As is.' },
    { name: 'a', version: '2.0.0', license: 'MIT', text: 'As is.' },
    { name: 'c', version: '', license: 'MPL-2.0', text: 'Its source is there.', source: 'https://example.com/c' },
  ])
  equal(file.match(/As is\./g)?.length, 1)
  ok(file.includes('a 2.0.0 (MIT)\nb 1.0.0 (MIT)\n\nAs is.\n'))
  match(file, /c \(MPL-2\.0\)\n {2}Its source: https:\/\/example\.com\/c\n/)
})

test('every crate of the lock and every npm package the app installs has a licence that may ship', () => {
  deepEqual(wrongs(), [])
})
