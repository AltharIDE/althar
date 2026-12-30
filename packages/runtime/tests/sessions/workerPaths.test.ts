import { join } from 'node:path'

import { requestSaid } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'

import { MVP_RULES } from '../../src/policy/rules/ruleContext'
import { decide } from '../../src/policy/rules/rules'
import { onWorkspace } from '../../src/sessions/workerPaths'

/*
 * A request from a worker names its files where they are there, and the rules read them where the task's folder is on the
 * workspace: all it names, what a changed call named before among it. Inert: paths, and nothing at them.
 */

const there = '/home/worker/tasks/kestrel'
const worktree = '/work/kestrel'
const context = { worktree, defaultBranch: 'main', project: { ...MVP_RULES, never: ['outside' as const] } }
const read = (asked: Parameters<typeof onWorkspace>[0]) => onWorkspace(asked, there, worktree)

const edit = (path: string) => ({
  title: 'Edit',
  kind: 'edit',
  input: { file_path: path },
  locations: [{ path }],
  meta: { claudeCode: { toolName: 'Edit' } },
})
const list = { title: 'Look at the notes', kind: 'read', input: {}, locations: [], meta: { claudeCode: { toolName: 'mcp__notes__list' } } }

describe('the paths of a request from a worker', () => {
  it('are read in the task’s folder on the workspace, those a changed call named before too', () => {
    const inside = read(requestSaid('meta', [edit(`${there}/src/a.ts`), list, {}]))
    assert.isTrue(inside.changed)
    assert.deepStrictEqual(inside.saidPaths, [join(worktree, 'src', 'a.ts')])
    assert.deepStrictEqual(inside.saidInputs?.[0], { file_path: join(worktree, 'src', 'a.ts') })
    const loose = read(requestSaid('meta', [edit(`${there}/src/a.ts`), list, { input: { path: `${there}/b.ts` } }, {}]))
    assert.deepStrictEqual(loose.saidLoose, [{ path: join(worktree, 'b.ts') }])
    assert.strictEqual(decide(inside, context).verdict, 'ask')
    // One beside it, or whose name only begins as its, stays outside.
    for (const path of ['/home/worker/other/a.ts', `${there}-old/a.ts`]) {
      const outside = read(requestSaid('meta', [edit(path), list, {}]))
      assert.deepStrictEqual(outside.saidPaths, [path])
      assert.strictEqual(decide(outside, context).verdict, 'deny', path)
    }
  })

  it('are those of its input as well, a patch’s files too, and nothing else of it', () => {
    const asked = read(requestSaid(undefined, [{ ...edit(`${there}/a.ts`), meta: undefined }]))
    assert.deepStrictEqual([asked.paths, asked.rawInput], [[join(worktree, 'a.ts')], { file_path: join(worktree, 'a.ts') }])
    assert.notStrictEqual(decide(asked, context).verdict, 'deny')
    const patch = (changes: unknown) => read({ ...asked, rawInput: { changes, content: there } }).rawInput
    assert.deepStrictEqual(patch({ [`${there}/a.ts`]: 1, '/b.ts': 2 }), {
      changes: { [join(worktree, 'a.ts')]: 1, '/b.ts': 2 },
      content: there,
    })
    assert.deepStrictEqual(patch([{ path: `${there}/a.ts`, kind: 'add' }, 'x']), {
      changes: [{ path: join(worktree, 'a.ts'), kind: 'add' }, 'x'],
      content: there,
    })
    assert.strictEqual(read({ ...asked, rawInput: 'words' }).rawInput, 'words')
  })
})
