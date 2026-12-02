import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { PermissionRequest } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'

import { irreversibleOf } from '../src/irreversible'
import { MVP_RULES, type RuleContext } from '../src/ruleContext'
import { decide } from '../src/rules'
import { ownFoldersOf } from '../src/sessionState'

/*
 * An artifact's chat in a project of several repositories starts in the folder that holds their copies side by side,
 * and writes its canvas beside them, in .althar/canvases/<name>/: its own folder, as a lead's worktree is its own. What
 * it writes, overwrites and runs there goes ahead unasked; what it deletes or replaces outside still asks.
 */

const request = (command: string): PermissionRequest => ({
  sessionId: 's',
  toolCallId: 't',
  title: command,
  kind: 'execute',
  paths: [],
  options: [],
  rawInput: { command },
})

/** A task's folder as Althar makes an artifact's chat's: two repositories' copies, its canvas with its files, and a folder that isn't its own. */
const fixture = () => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-artifact-')))
  const task = join(root, 'christmas-icon-first-directions')
  const repositories = ['althar', 'althar-mobile'].map((name) => {
    mkdirSync(join(task, name, '.git'), { recursive: true })
    return { worktree: join(task, name), within: null } as never
  })
  const canvas = join(task, '.althar', 'canvases', 'christmas-icon')
  mkdirSync(canvas, { recursive: true })
  for (const file of ['icons.js', 'board.css', 'star.html']) writeFileSync(join(canvas, file), '// the only copy\n')
  writeFileSync(join(task, 'notes.md'), 'The person’s notes.\n')
  const outside = join(root, 'notes')
  mkdirSync(outside)
  writeFileSync(join(outside, 'icons.js'), '// someone else’s\n')
  return { task, repositories, canvas, outside }
}

describe('an artifact’s chat in its own folder', () => {
  const { task, repositories, canvas, outside } = fixture()
  // Allow everything, every project's default: only what can't be undone asks.
  const chat: RuleContext = {
    worktree: task,
    worktrees: ownFoldersOf({ cwd: task, repositories }),
    defaultBranch: 'main',
    shell: canvas,
    // Not the temp folder the fixture is in, which anything may write: only the chat's own folders.
    scratch: ['/dev/null'],
    project: { ...MVP_RULES, mode: 'allow' },
  }
  const asked = (command: string, context = chat) => {
    const verdict = decide(request(command), context)
    return { verdict: verdict.verdict, card: irreversibleOf(request(command), context) }
  }

  const own = [
    // As the Christmas icon's chat wrote its boards: a page for each, then the canvas, from a heredoc.
    `for b in overview star snow; do cat > $b.html <<EOF
<!doctype html><html><head><link rel="stylesheet" href="board.css"></head><body data-board="$b"><script src="icons.js"></script></body></html>
EOF
done
cat > canvas.json <<'EOF'
{ "pages": [ { "name": "Compare", "boards": [ { "name": "Six directions", "file": "overview.html", "width": 1440, "height": 1060 } ] } ] }
EOF
node -e "global.window={};require('./icons.js')"
ls`,
    // A python rewrite of its own icons.js, and what it replaces and clears away after.
    `python3 - <<'PY'
src = open('icons.js').read()
open('icons.js', 'w').write(src.replace('jumper', 'sweater'))
PY`,
    `cd ${canvas} && cp icons.js icons.new.js && mv -f icons.new.js icons.js && rm -f star.html board.css`,
    `cat icons.js > ${canvas}/icons.js && rm -rf ${canvas}/old`,
  ]

  it('writes, overwrites and runs scripts there without asking', () => {
    for (const command of own) assert.deepStrictEqual(asked(command), { verdict: 'allow', card: undefined }, command)
  })

  it('asked before, when the rules knew only the copies of its repositories as its own', () => {
    const before = { ...chat, worktrees: repositories.map((repository: { worktree: string }) => repository.worktree) }
    assert.strictEqual(asked(own[2] ?? '', before).verdict, 'ask')
    assert.strictEqual(asked(own[2] ?? '', before).card?.stays, 'It may be the only copy, and it doesn’t go to the Bin.')
  })

  it('still asks before it deletes or replaces what is outside it', () => {
    // Elsewhere on the computer, and in the folder that holds its copies, beside its canvases but not in them.
    for (const command of [`rm -f ${outside}/icons.js`, `mv -f icons.js ${outside}/icons.js`, 'rm ../../../notes.md']) {
      const found = asked(command)
      assert.strictEqual(found.verdict, 'ask', command)
      assert.strictEqual(found.card?.stays, 'It may be the only copy, and it doesn’t go to the Bin.', command)
    }
  })
})
