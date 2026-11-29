import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { ChangedFile } from '../src/diffs'
import { diffWords, sharedPaths, touchedWords, type RepositoryChange, type TaskChange } from '../src/otherTasks'

/*
 * Another task's change in words, as a lead reads it (otherTasks.ts), from changes made up here rather than read from
 * git: a task with no folder here; one of several repositories, each file named under its repository's slug, a renamed
 * one under both its names; where each was read from, its branch's start said as best it can be; a list too long to name
 * every file; and files asked for that aren't in it. Nothing here has a base to diff against, so no git is run.
 */

const file = (path: string, more: Partial<ChangedFile> = {}): ChangedFile => ({
  path,
  from: null,
  status: 'modified',
  add: 1,
  del: 0,
  binary: false,
  uncommitted: false,
  ...more,
})

const repository = (slug: string, more: Partial<RepositoryChange> = {}): RepositoryChange => ({
  slug,
  name: slug.toUpperCase(),
  path: `/w/${slug}`,
  branch: `althar/${slug}`,
  startedFrom: null,
  toward: null,
  from: { kind: 'folder', local: false },
  readIn: `/w/${slug}`,
  base: null,
  head: null,
  files: [],
  ...more,
})

const task = { slug: 'go-service', title: 'Go service for payments' }

describe('another task’s change in words', () => {
  it.effect('says there is nothing to read where it has no folder here', () =>
    Effect.gen(function* () {
      const read = yield* diffWords(task, { repositories: [], several: false }, {})
      assert.strictEqual(
        read,
        'go-service: Go service for payments. Read-only: nothing here changes it, or the folder it works in.\n\nIt has no folder on this computer yet: nothing to read.',
      )
    }),
  )

  it.effect('names each repository of several, where each was read from, and its files under its slug', () =>
    Effect.gen(function* () {
      const change: TaskChange = {
        several: true,
        repositories: [
          repository('web', {
            from: { kind: 'branch', why: 'away' },
            base: '0123456789abcdef0123',
            toward: 'release/0.8.0',
            files: [file('b.ts', { from: 'a.ts', status: 'renamed', add: 0 }), file('logo.png', { status: 'added', binary: true })],
          }),
          repository('api', { from: { kind: 'nothing', why: 'unbranched' }, readIn: null }),
          repository('site', { from: { kind: 'branch', why: 'away' }, base: 'fedcba9876543210' }),
          repository('docs', { from: { kind: 'branch', why: 'gone' }, files: [file('x.md', { del: 2 })] }),
        ],
      }
      const read = yield* diffWords(task, change, { paths: ['./web/nowhere.ts', 'api/missing.ts'] })
      assert.include(
        read,
        "WEB: its branch althar/web as committed against 0123456789ab, where its branch started from release/0.8.0: it works Local, and the person's checkout isn't on its branch now, so nothing uncommitted is read.",
      )
      assert.include(read, 'API: no branch yet: it has changed nothing in the repository.')
      assert.include(read, 'DOCS: its branch althar/docs as committed: its folder was removed, so nothing uncommitted is read.')
      assert.include(
        read,
        'SITE: its branch althar/site as committed against fedcba987654, where its branch started from its default branch: it works Local',
      )
      assert.include(read, 'Files it changed (3, +2 −2):')
      assert.include(read, '- web/b.ts: renamed from web/a.ts, +0 −0')
      assert.include(read, '- web/logo.png: added, binary')
      assert.include(read, '- docs/x.md: modified, +1 −2')
      // None of the files asked for is in it: each is said, and nothing is read.
      assert.isTrue(read.endsWith('Not in its change, so not read: web/nowhere.ts, api/missing.ts.'))
      // One that is, by the name the list gives it, is read: its diff, here without a base to read it against, is empty.
      const some = yield* diffWords(task, change, { paths: ['docs/x.md'] })
      assert.notInclude(some, 'Not in its change')
      assert.isTrue(some.endsWith('- docs/x.md: modified, +1 −2\n\n'))
    }),
  )

  it.effect('names the first files of a long list, and how many more', () =>
    Effect.gen(function* () {
      const files = Array.from({ length: 205 }, (_, at) => file(`f${String(at).padStart(3, '0')}.ts`))
      const read = yield* diffWords(task, { several: false, repositories: [repository('web', { files })] }, { paths: [] })
      assert.include(read, "Read from its worktree, /w/web, on althar/web, as it stands now: what isn't committed included.")
      assert.include(read, 'Files it changed (205, +205 −0):')
      assert.include(read, '- f199.ts: modified')
      assert.notInclude(read, '- f200.ts')
      assert.include(read, '… and 5 more.')
    }),
  )
})

describe('the files a change touches, in a few words', () => {
  it('names the first few, says how many more, and says nothing of uncommitted work where there is none', () => {
    const change: TaskChange = {
      several: true,
      repositories: [
        repository('web', { files: ['a', 'b', 'c', 'd'].map((name) => file(`${name}.ts`)) }),
        repository('api', { files: [file('e.ts'), file('f.ts')] }),
      ],
    }
    assert.strictEqual(touchedWords(change, 3), 'changes web/a.ts, web/b.ts, web/c.ts and 3 more')
    assert.strictEqual(touchedWords(change), 'changes web/a.ts, web/b.ts, web/c.ts, web/d.ts, api/e.ts, api/f.ts')
    assert.strictEqual(touchedWords({ several: false, repositories: [repository('web')] }), 'no files changed yet')
  })
})

describe('the files two changes share', () => {
  it('finds a renamed file by either of its names, on either side', () => {
    const renamed = (files: ReadonlyArray<ChangedFile>): TaskChange => ({ several: false, repositories: [repository('web', { files })] })
    const mine = renamed([file('new.ts', { from: 'old.ts', status: 'renamed' })])
    assert.deepStrictEqual(sharedPaths(mine, renamed([file('old.ts')])), ['new.ts'])
    assert.deepStrictEqual(sharedPaths(renamed([file('old.ts')]), mine), ['old.ts'])
    assert.deepStrictEqual(sharedPaths(mine, renamed([file('other.ts', { from: 'gone.ts', status: 'renamed' })])), [])
  })
})
