import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, beforeEach, expect, it } from 'vite-plus/test'

import { stagedIn } from '../src/scenario/disk'

let folder = ''
beforeEach(() => {
  folder = mkdtempSync(join(tmpdir(), 'althar-index-'))
})
afterEach(() => rmSync(folder, { recursive: true, force: true }))

const git = (...args: ReadonlyArray<string>) => execFileSync('git', args, { cwd: folder, encoding: 'utf8' })

it('reads an index of git’s as what it stages, whenever its files were written', () => {
  git('init', '-q')
  for (const name of ['a', 'seven77', 'eight888', 'a name with spaces, and é.md']) writeFileSync(join(folder, name), `${name}\n`)
  git('add', '-A')
  const listed = git('-c', 'core.quotePath=false', 'ls-files', '--stage').trimEnd().split('\n')
  expect(stagedIn(readFileSync(join(folder, '.git', 'index')))).toEqual(listed.map((line) => line.replace('\t', ' ')))
})

it('reads no other file as one', () => {
  expect(stagedIn(Buffer.from('DIRC'))).toBeNull()
  expect(stagedIn(Buffer.from('# Ledger, and nothing of git’s\n'))).toBeNull()
})
