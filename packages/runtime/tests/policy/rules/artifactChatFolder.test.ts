import { mkdirSync, mkdtempSync, realpathSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { PermissionRequest } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'

import { irreversibleOf } from '../../../src/policy/rules/irreversible'
import { MVP_RULES, type RuleContext } from '../../../src/policy/rules/ruleContext'
import { places } from '../../../src/policy/rules/rulePaths'
import { decide } from '../../../src/policy/rules/rules'
import { ownPlacesOf, type TaskRepository } from '../../../src/sessions/state'

/*
 * An artifact's chat in a project of several repositories starts in the folder that holds their copies side by side,
 * and writes its canvas beside them, in .althar/canvases/<name>/: its own folder, as a lead's worktree is its own. What
 * it writes, overwrites and runs there goes ahead unasked; what it deletes or replaces outside still asks, and so does
 * what a link at .althar or .althar/canvases leads to.
 */

const ONLY_COPY = 'It may be the only copy, and it doesn’t go to the Bin.'

const request = (command: string): PermissionRequest => ({
  sessionId: 's',
  toolCallId: 't',
  title: command,
  kind: 'execute',
  paths: [],
  options: [],
  rawInput: { command },
})

const repository = (worktree: string) => ({ worktree, within: null, local: 0 }) as unknown as TaskRepository

/** A folder that isn't the task's, with a file in it that may be someone's only copy. */
const elsewhere = (root: string) => {
  const outside = join(root, 'notes')
  mkdirSync(outside)
  writeFileSync(join(outside, 'icons.js'), '// someone else’s\n')
  return outside
}

/** A task's folder as Althar makes an artifact's chat's: two repositories' copies, its canvas with its files, and a folder that isn't its own. */
const fixture = () => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-artifact-')))
  const task = join(root, 'christmas-icon-first-directions')
  const repositories = ['althar', 'althar-mobile'].map((name) => {
    mkdirSync(join(task, name, '.git'), { recursive: true })
    return repository(join(task, name))
  })
  const canvas = join(task, '.althar', 'canvases', 'christmas-icon')
  mkdirSync(canvas, { recursive: true })
  for (const file of ['icons.js', 'board.css', 'star.html']) writeFileSync(join(canvas, file), '// the only copy\n')
  writeFileSync(join(task, 'notes.md'), 'The person’s notes.\n')
  return { root, task, repositories, canvas, outside: elsewhere(root) }
}

/** Allow everything, every project's default: only what can't be undone asks. Not the temp folder the fixture is in, which anything may write. */
const rulesOf = (thread: { cwd: string; repositories: ReadonlyArray<TaskRepository> }, shell: string): RuleContext => ({
  ...ownPlacesOf(thread),
  defaultBranch: 'main',
  shell,
  scratch: ['/dev/null'],
  project: { ...MVP_RULES, mode: 'allow' },
})

const asked = (command: string, context: RuleContext) => {
  const verdict = decide(request(command), context)
  return { verdict: verdict.verdict, card: irreversibleOf(request(command), context) }
}

describe('an artifact’s chat in its own folder', () => {
  const { task, repositories, canvas, outside } = fixture()
  const chat = rulesOf({ cwd: task, repositories }, canvas)

  const own = [
    // As the Christmas icon's chat wrote its boards: a page for each, then the canvas, from a heredoc.
    `for b in overview star snow; do cat > $b.html <<EOF
<!doctype html><html><head><link rel="stylesheet" href="board.css"></head><body data-board="$b"><script src="icons.js"></script></body></html>
EOF
done
cat > canvas.json <<'EOF'
{ "pages": [ { "name": "Compare", "boards": [ { "name": "Six directions", "file": "overview.html", "width": 1440, "height": 1060 } ] } ] }
EOF
node -e "global.window={};require(require('path').resolve('icons.js'))"
ls`,
    // A python rewrite of its own icons.js, and what it replaces and clears away after.
    `python3 - <<'PY'
src = open('icons.js').read()
open('icons.js', 'w').write(src.replace('jumper', 'sweater'))
PY`,
    `cd ${canvas} && cp icons.js icons.new.js && mv -f icons.new.js icons.js && rm -f star.html board.css`,
    `cat icons.js > ${canvas}/icons.js && rm -rf ${canvas}/old`,
  ]

  it('is among the places its session’s rules read as its own', () => {
    assert.deepStrictEqual(ownPlacesOf({ cwd: task, repositories }), {
      worktree: task,
      worktrees: [join(task, 'althar'), join(task, 'althar-mobile')],
      canvases: join(task, '.althar', 'canvases'),
      shared: [],
    })
  })

  it('writes, overwrites and runs scripts there without asking', () => {
    for (const command of own) assert.deepStrictEqual(asked(command, chat), { verdict: 'allow', card: undefined }, command)
  })

  it('asked before, when the rules knew only the copies of its repositories as its own', () => {
    const { canvases: _, ...before } = chat
    assert.strictEqual(asked(own[2] ?? '', before).verdict, 'ask')
    assert.strictEqual(asked(own[2] ?? '', before).card?.stays, ONLY_COPY)
  })

  it('still asks before it deletes or replaces what is outside it', () => {
    // Elsewhere on the computer, and in the folder that holds its copies, beside its canvases but not in them.
    for (const command of [`rm -f ${outside}/icons.js`, `mv -f icons.js ${outside}/icons.js`, 'rm ../../../notes.md']) {
      const found = asked(command, chat)
      assert.strictEqual(found.verdict, 'ask', command)
      assert.strictEqual(found.card?.stays, ONLY_COPY, command)
    }
  })
})

describe('a canvases folder linked elsewhere', () => {
  it('is taken as it was found, though it is made a link after the rules look', () => {
    const { task, repositories, outside } = fixture()
    const canvases = join(task, '.althar', 'canvases')
    // Found where it says when the rules look, and a link to a folder elsewhere at any lookup after.
    let looked = 0
    const realPath = (path: string) => (path === canvases && looked++ > 0 ? outside : realpathSync(path))
    const own = places({ ...rulesOf({ cwd: task, repositories }, task), realPath }).worktrees
    assert.include(own, canvases)
    assert.notInclude(own, outside)
  })

  it('is not the task’s own, whether .althar or .althar/canvases is the link, beside several copies or in one', () => {
    const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-linked-')))
    const outside = elsewhere(root)
    // Beside two copies, .althar itself is a link to a folder that holds a canvases folder of its own.
    const several = join(root, 'several')
    const copies = ['api', 'web'].map((name) => {
      mkdirSync(join(several, name, '.git'), { recursive: true })
      return repository(join(several, name))
    })
    mkdirSync(join(outside, 'canvases'))
    writeFileSync(join(outside, 'canvases', 'notes.md'), 'Someone’s.\n')
    symlinkSync(outside, join(several, '.althar'))
    // In one worktree, .althar/canvases is a link straight to that folder.
    const one = join(root, 'one')
    mkdirSync(join(one, '.git'), { recursive: true })
    mkdirSync(join(one, '.althar'))
    symlinkSync(outside, join(one, '.althar', 'canvases'))

    for (const [thread, inLink] of [
      [{ cwd: several, repositories: copies }, join(several, '.althar', 'canvases', 'notes.md')],
      [{ cwd: one, repositories: [repository(one)] }, join(one, '.althar', 'canvases', 'icons.js')],
    ] as const) {
      const rules = rulesOf(thread, thread.cwd)
      for (const command of [`rm -f ${inLink}`, `rm -f ${outside}/icons.js`]) {
        const found = asked(command, rules)
        assert.strictEqual(found.verdict, 'ask', command)
        assert.strictEqual(found.card?.stays, ONLY_COPY, command)
      }
    }
  })
})
