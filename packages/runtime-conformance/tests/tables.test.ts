import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { afterEach, beforeEach, expect, it } from 'vite-plus/test'

import { bindingsIn, idsIn, indexed, lastIn, placesIn, putBeside, readTables, recorded } from '../src/scenario/tables'

let profile = ''
beforeEach(() => {
  profile = mkdtempSync(join(tmpdir(), 'althar-tables-'))
})
afterEach(() => rmSync(profile, { recursive: true, force: true }))

const made = (...sql: ReadonlyArray<string>) => {
  const db = new DatabaseSync(join(profile, 'althar.sqlite'))
  for (const one of sql) db.exec(one)
  db.close()
}

it('reads a profile with no store yet as one that holds nothing', async () => {
  expect(readTables(profile)).toEqual({})
  expect(placesIn(profile)).toEqual({ cursor: 0, sequence: 0 })
  expect(recorded(profile, { last: 'tasks', says: { state: 'open' } })).toBe(false)
  expect(idsIn(profile)).toEqual(new Set())
  expect(bindingsIn(profile)).toEqual({})
  expect(lastIn(profile)).toEqual({})
  await indexed(profile)
})

it('reads the last places and the last row of a store nothing was written in as none', () => {
  made(
    'CREATE TABLE change_log (cursor INTEGER)',
    'CREATE TABLE record_events (sequence INTEGER)',
    'CREATE TABLE tasks (id TEXT, state TEXT)',
  )
  expect(placesIn(profile)).toEqual({ cursor: 0, sequence: 0 })
  expect(recorded(profile, { last: 'tasks', says: { state: 'open' } })).toBe(false)
  expect(idsIn(profile)).toEqual(new Set())
})

it('puts a row that names the last of a table with none as naming nothing, and all of them or none', () => {
  made('CREATE TABLE tasks (id TEXT)', 'CREATE TABLE threads (id TEXT, task_id TEXT, said TEXT)')
  putBeside(profile, [{ into: 'threads', row: { id: 'one', task_id: { lastOf: 'tasks' }, said: { words: 'Hello' } } }])
  const kept = { id: 'one', task_id: null, said: '{"words":"Hello"}' }
  expect(readTables(profile).threads?.rows).toEqual([kept])
  expect(() =>
    putBeside(profile, [
      { last: 'threads', set: { said: 'Changed' } },
      { into: 'nowhere', row: { id: 'two' } },
    ]),
  ).toThrow('nowhere')
  expect(readTables(profile).threads?.rows).toEqual([kept])
})
