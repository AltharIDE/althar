import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, realpathSync, renameSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, showPanes, startTask, toConversation } from './driver/flows'
import { standInEditor } from './support'

/*
 * The code an agent names, in a real window with the fake agents, which say
 * back what they are told: the coordinator's names, on main, peeked at and
 * opened beside its conversation, then beside the board; a lead's, in its
 * task's worktree, with what the task changed in it; and each in the
 * person's editor, at its line. The screenshots it takes, and what the
 * editor was asked to open, are this change's own evidence
 * (test-results/code-*).
 */

/** The panel's button to the person's editor, or to the file manager where there is none; not the one to another editor. */
const IN_EDITOR = /^(Open in (?!another)|Show in )/

/** A path as the stand-in for the editor says it, on every system. */
const slashed = (path: string) => path.replaceAll('\\', '/')

/** What the editor is to be asked for a file at its line: the file at the line; the file manager, which takes no line, the file. */
const askedFor = (label: string, file: string, line: number) => (label.startsWith('Show in') ? file : `${file}:${line}`)

test('opens the code an agent names: a peek at its lines, the file beside the conversation, what a task changed in it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const editor = standInEditor(home)
  const app = await launch(home, { PATH: editor.path })
  const page = app.window
  try {
    const checkout = repository(projects)
    await openFirstProject(app, checkout)
    await showPanes(page, { conversation: true, board: false })

    // The coordinator's names, read on main: a file and its line, a path that isn't there, and a command, which stays code.
    await say(page, 'The title is in `README.md:1`. The plan was `docs/plan.md`; `npm test` checks it.')
    const named = page.getByRole('button', { name: 'Open README.md:1' }).last()
    await expect(named).toBeVisible()
    await expect(page.getByRole('button', { name: 'Open docs/plan.md' }).last()).toBeVisible()
    await expect(page.getByText('npm test', { exact: true }).last()).toBeVisible()

    // Pointed at, a peek at its lines.
    await named.hover()
    const peek = page.getByRole('dialog', { name: 'README.md:1' })
    await expect(peek).toBeVisible()
    await expect(peek.getByText('# kestrel')).toBeVisible()
    await page.still()
    await peek.screenshot({ path: 'test-results/code-peek.png' })

    // Pressed, the whole file beside the conversation, on main.
    await named.click()
    const panel = page.getByRole('complementary', { name: 'README.md' })
    await expect(panel).toBeVisible()
    await expect(panel.getByText('main', { exact: true })).toBeVisible()
    await page.mouse.move(10, 400)
    await page.still()
    await page.screenshot({ path: 'test-results/code-coordinator.png' })

    // In the person's editor, from the person's own checkout, at its line.
    const inEditor = panel.getByRole('button', { name: IN_EDITOR })
    const label = (await inEditor.textContent()) ?? ''
    await inEditor.click()
    await expect.poll(editor.asked).toContain(askedFor(label, slashed(join(realpathSync(checkout), 'README.md')), 1))

    // Its edge drags it wider; the width stays.
    const edge = page.getByRole('separator', { name: 'Width of the panel' })
    const was = Number(await edge.getAttribute('aria-valuenow'))
    const box = await edge.boundingBox()
    if (box === null) throw new Error('No edge to drag')
    await page.mouse.move(box.x + box.width / 2, box.y + 200)
    await page.mouse.down()
    await page.mouse.move(box.x - 140, box.y + 200, { steps: 8 })
    await page.mouse.up()
    await expect.poll(async () => Number(await edge.getAttribute('aria-valuenow'))).toBeGreaterThan(was + 100)

    // A path that isn't there says so, with nothing to open.
    await page.getByRole('button', { name: 'Open docs/plan.md' }).last().click()
    const missing = page.getByRole('complementary', { name: 'plan.md' })
    await expect(missing.getByText('There’s no such file')).toBeVisible()

    // The names of the conversation, one after another: by the panel's arrows, and by ⌥↓ and ⌥↑.
    await missing.getByRole('button', { name: 'The reference before' }).click()
    await expect(panel).toBeVisible()
    await panel.getByRole('button', { name: 'The next reference' }).click()
    await expect(missing).toBeVisible()
    // The name of the one shown stays in view in the conversation, however long the message it is in.
    await expect(page.getByRole('button', { name: 'Open docs/plan.md' }).last()).toBeInViewport()
    await page.keyboard.press('Alt+ArrowUp')
    await expect(panel).toBeVisible()
    await page.keyboard.press('Alt+ArrowDown')
    await expect(missing).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('complementary')).toHaveCount(0)

    // Beside the board, where the conversation has no room to share, the file opens over the board against it.
    await showPanes(page, { conversation: true, board: true })
    await page.getByRole('button', { name: 'Open README.md:1' }).last().click()
    await expect(page.getByRole('complementary', { name: 'README.md' })).toBeVisible()
    await page.mouse.move(10, 400)
    await page.still()
    await page.screenshot({ path: 'test-results/code-beside-board.png' })
    // It is reached from the conversation, before the board it covers.
    await page.getByRole('separator', { name: 'Width of the conversation' }).focus()
    await page.keyboard.press('Tab')
    await expect(page.getByRole('button', { name: 'The reference before' })).toBeFocused()
    await edge.focus()
    await page.keyboard.press('Tab')
    await expect(page.getByRole('button', { name: 'Collapse Up next' })).toBeFocused()
    await page.keyboard.press('Escape')
    await showPanes(page, { conversation: true, board: false })

    // A lead's names, in its task's worktree: the file it committed, with what the task changed in it.
    await startTask(page, 'Add a retry to checkout', '[lead:finish] [lead:edit]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, 'Is `change.txt:1` the one you changed?')
    const changed = page.getByRole('button', { name: 'Open change.txt:1' }).last()
    await expect(changed).toBeVisible()
    await changed.click()
    const file = page.getByRole('complementary', { name: 'change.txt' })
    await expect(file).toBeVisible()
    // Before it, the one the lead's report names.
    await file.getByRole('button', { name: 'The reference before' }).click()
    await expect(page.getByRole('complementary', { name: 'checkout.ts' })).toBeVisible()
    await page.keyboard.press('Alt+ArrowDown')
    await expect(file).toBeVisible()
    await file.getByRole('radio', { name: /^Change/ }).click()
    await expect(file.getByRole('group', { name: 'change.txt' })).toBeVisible()
    await page.mouse.move(10, 400)
    await page.still()
    await page.screenshot({ path: 'test-results/code-task-change.png' })

    // In the editor, from the task's worktree, not the person's checkout, at its line.
    const before = editor.asked().length
    await file.getByRole('button', { name: IN_EDITOR }).click()
    await expect.poll(() => editor.asked().slice(before)).toContain(askedFor(label, '/change.txt', 1))
    const asked = editor.asked().slice(before)
    expect(asked).toContain(slashed(realpathSync(join(home, 'worktrees'))))
    expect(asked).not.toContain(slashed(realpathSync(checkout)))
    writeFileSync('test-results/code-opened.log', editor.asked())

    // It stays beside the task's outputs, as beside its conversation.
    await page.getByRole('radio', { name: /^Outputs/ }).click()
    await expect(page.getByRole('button', { name: /^Review the diff/ })).toBeVisible()
    await expect(file).toBeVisible()
  } finally {
    await app.close()
  }
})

test('a name whose lines were rewritten since opens them as they were when it was said', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const checkout = repository(projects)
  let app = await launch(home)
  await openFirstProject(app, checkout)
  await say(app.window, 'The title is in `README.md:1`.')
  await expect(app.window.getByRole('button', { name: 'Open README.md:1' }).last()).toBeVisible()
  await app.close()
  // The title rewritten, on the branch it is read from, a minute after it was said: git keeps whole seconds, and one made in the second
  // the words came in would be what they were said of.
  const later = new Date(Date.now() + 60_000).toISOString()
  const git = (...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=t@althar.test', ...args], {
      cwd: checkout,
      env: { ...process.env, GIT_AUTHOR_DATE: later, GIT_COMMITTER_DATE: later },
    })
  writeFileSync(join(checkout, 'README.md'), '# Another name\n')
  git('commit', '-q', '-am', 'Rename it')
  app = await launch(home)
  const page = app.window
  try {
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await showPanes(page, { conversation: true, board: false })
    await page.getByRole('button', { name: 'Open README.md:1' }).last().click()
    const panel = page.getByRole('complementary', { name: 'README.md' })
    await expect(panel.getByText('# kestrel')).toBeVisible()
    await expect(panel.getByRole('radio', { name: /^When said/ })).toBeChecked()
    // And as they are now, a press away.
    await panel.getByRole('button', { name: 'See it now' }).click()
    await expect(panel.getByText('# Another name')).toBeVisible()
  } finally {
    await app.close()
  }
})

test('a change that can’t be read ends its reading, beside the conversation', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    const checkout = repository(projects)
    await openFirstProject(app, checkout)
    await startTask(page, 'Add a retry to checkout', '[lead:finish] [lead:edit]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, 'Is `change.txt:1` the one you changed?')
    await page.getByRole('button', { name: 'Open change.txt:1' }).last().click()
    const file = page.getByRole('complementary', { name: 'change.txt' })
    const change = file.getByRole('radio', { name: /^Change/ })
    await expect(change).toBeVisible()
    await expect(change).not.toBeChecked()
    // Its repository can't be read any more: the lines on show stay, and what changed in them can't be told.
    renameSync(join(checkout, '.git', 'objects'), join(checkout, '.git', 'gone'))
    await change.click()
    await expect(file.getByText('The task didn’t change this file.')).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/code-unread.png' })
  } finally {
    await app.close()
  }
})
