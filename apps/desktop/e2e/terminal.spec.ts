import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { budget } from '@althar/testing/budget'

import { repository } from '../tests/repository'
import { appKind, expect, launch, type Win } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { terminalKeys } from './driver/edges'

/*
 * The status line and its terminals, in the built app with a real shell: a
 * terminal opens at once in the project's repository, takes keys, says what
 * runs in front of its shell, and asks before closing stops it; a run that
 * fails shows along the line, its output a press away with Help me fix it,
 * and goes with its X. Quit asks first while something runs in a terminal,
 * and not for an idle shell.
 */

const env = {
  ...process.env,
  GIT_AUTHOR_NAME: 'Test',
  GIT_AUTHOR_EMAIL: 't@althar.test',
  GIT_COMMITTER_NAME: 'Test',
  GIT_COMMITTER_EMAIL: 't@althar.test',
}

const WINDOWS = process.platform === 'win32'
/** A program that goes on in front of the shell: PowerShell's own `sleep` is no program. */
const GOES_ON = WINDOWS ? { typed: 'ping -n 60 127.0.0.1\n', name: 'PING' } : { typed: 'sleep 60\n', name: 'sleep' }

/** What a shell wrote to a file by `>`: Windows' PowerShell writes it in UTF-16, its lines ended as Windows ends them. */
const wrote = (path: string) => {
  const bytes = readFileSync(path)
  const text = bytes[0] === 0xff && bytes[1] === 0xfe ? bytes.subarray(2).toString('utf16le') : bytes.toString('utf8')
  return text.replaceAll('\r\n', '\n')
}

/** Opens a terminal with Ctrl+`, pressed again until the screen has drawn and listens. */
const openTerminal = async (page: Win) => {
  const open = line(page).getByRole('button', { name: 'kestrel', exact: true })
  await expect
    .poll(async () => {
      if ((await open.count()) === 0) await page.keyboard.press('Control+Backquote')
      return open
        .waitFor({ timeout: budget.small })
        .then(() => true)
        .catch(() => false)
    })
    .toBe(true)
}

const line = (page: Win) => page.getByLabel('Runs and terminals', { exact: true })
const drawer = (page: Win) => page.getByRole('region', { name: 'Runs and terminals drawer' })

test('a terminal opens in the project’s repository, says what runs in it, and asks before closing stops it; a failed run shows along the line', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  writeFileSync(
    join(repo, 'package.json'),
    JSON.stringify({
      name: 'kestrel',
      private: true,
      scripts: { dev: 'node -e "console.error(\'error: log file changed but frozen\'); process.exit(1)"' },
    }),
  )
  execFileSync('git', ['add', '.'], { cwd: repo, env })
  execFileSync('git', ['commit', '-q', '-m', 'A dev script that fails'], { cwd: repo, env })
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1280, 820)
    await openFirstProject(app, repo)
    // Nothing runs and no terminal is open: the line has the way to start one, and nothing else.
    await expect(line(page).getByRole('button', { name: /^New terminal/ })).toBeVisible()
    await expect(line(page).getByRole('listitem')).toHaveCount(0)

    // Ctrl+`: a terminal at once, in the drawer, with the keys.
    await openTerminal(page)
    await expect(drawer(page)).toBeVisible()
    await expect(terminalKeys(app, drawer(page))).toBeFocused()
    // What is typed reaches a real shell, in the project's repository.
    await page.keyboard.type('echo "typed in Althar" > from-the-terminal.txt\n')
    const typed = join(repo, 'from-the-terminal.txt')
    await expect.poll(() => (existsSync(typed) ? wrote(typed) : null)).toBe('typed in Althar\n')
    if (!WINDOWS) {
      const path = join(repo, 'meeting\\notes.txt')
      writeFileSync(path, 'Read from the dropped file\n')
      await page.keyboard.type('cat ')
      await terminalKeys(app, drawer(page)).dropFiles([path])
      await page.keyboard.type('> copied-terminal-file.txt\n')
      const copied = join(repo, 'copied-terminal-file.txt')
      await expect.poll(() => (existsSync(copied) ? readFileSync(copied, 'utf8') : null)).toBe('Read from the dropped file\n')
    }
    await page.keyboard.type('printf "\\033[32mgreen\\033[0m and \\033[1mbold\\033[0m\\n"; ls\n')
    await expect(
      drawer(page)
        .getByText(/kestrel/)
        .first(),
    ).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/terminal-open.png' })

    // Something runs in front of the shell: the line says so, and closing it asks first.
    await page.keyboard.type(GOES_ON.typed)
    const item = line(page).getByRole('listitem').filter({ hasText: 'kestrel' })
    await expect(item).toContainText(GOES_ON.name)
    // Escape is the shell's while the terminal has the keys: the drawer stays.
    await page.keyboard.press('Escape')
    await expect(drawer(page)).toBeVisible()
    await item.hover()
    await item.getByRole('button', { name: 'Close kestrel' }).click()
    const ask = page.getByRole('dialog', { name: 'Close terminal' })
    await expect(ask).toContainText(`${GOES_ON.name} is still running in it. Closing the terminal stops it.`)
    await page.still()
    await page.screenshot({ path: 'test-results/terminal-close-asks.png' })
    await ask.getByRole('button', { name: 'Keep' }).click()
    await expect(item).toBeVisible()
    await item.hover()
    await item.getByRole('button', { name: 'Close kestrel' }).click()
    await page.getByRole('dialog', { name: 'Close terminal' }).getByRole('button', { name: 'Close terminal' }).click()
    await expect(item).toHaveCount(0)

    // A run that fails: on the line as it ended, its output a press away, with Help me fix it and a terminal where it ran.
    await page.getByRole('button', { name: 'Run', exact: true }).click()
    await page.getByRole('dialog', { name: 'What it runs' }).getByRole('button', { name: 'Run npm run dev' }).click()
    await page.keyboard.press('Escape')
    const run = line(page).getByRole('listitem').filter({ hasText: 'npm run dev' })
    await expect(run).toContainText('Exited 1')
    await run
      .getByRole('button', { name: /npm run dev/ })
      .first()
      .click()
    await expect(drawer(page)).toContainText('error: log file changed but frozen')
    await expect(drawer(page).getByRole('button', { name: 'Help me fix it' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/terminal-failed-run.png' })
    // In dark, the same.
    await page.emulate({ colorScheme: 'dark' })
    await drawer(page).getByRole('button', { name: 'Open a terminal where it ran' }).click()
    await expect(terminalKeys(app, drawer(page))).toBeFocused()
    // The shell says it has printed by a file it writes after: the terminal draws on a canvas, with no text to look for.
    const printed = join(home, 'dark-printed')
    const touch = WINDOWS ? 'New-Item' : 'touch'
    await page.keyboard.type(`pwd; printf "\\033[31mred\\033[0m \\033[33myellow\\033[0m \\033[34mblue\\033[0m\\n"; ${touch} '${printed}'\n`)
    await expect.poll(() => existsSync(printed)).toBe(true)
    await page.still()
    await page.screenshot({ path: 'test-results/terminal-dark.png' })
    await page.emulate({ colorScheme: 'light' })
    // Help me fix it lowers the drawer and puts the prompt in the composer.
    await run
      .getByRole('button', { name: /npm run dev/ })
      .first()
      .click()
    await drawer(page).getByRole('button', { name: 'Help me fix it' }).click()
    await expect(drawer(page)).toHaveCount(0)
    // A run that ended goes with its X at once.
    await run.hover()
    await run.getByRole('button', { name: 'Close npm run dev' }).click()
    await expect(run).toHaveCount(0)
    await page.still()
    await page.screenshot({ path: 'test-results/terminal-line-at-rest.png' })
  } finally {
    await app.close()
  }
})

test('a terminal closed as the runtime crashes says why it couldn’t be, along the foot, until that is put away', async () => {
  test.skip(appKind() === 'electron', 'its window is made anew on the runtime after it: foot.test.tsx holds what its foot says')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1280, 820)
    await openFirstProject(app, repository(home))
    await openTerminal(page)
    const item = line(page).getByRole('listitem').filter({ hasText: 'kestrel' })
    // Gone at once; the runtime never answers for it.
    const release = await page.holdRuntime('CloseTerminal')
    await item.hover()
    await item.getByRole('button', { name: 'Close kestrel' }).click()
    await expect(item).toHaveCount(0)
    await app.crashRuntime()
    await release()
    const why = page.getByRole('alert').filter({ has: page.getByRole('button', { name: 'Dismiss', exact: true }) })
    await expect(why).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/terminal-not-closed.png' })
    await why.getByRole('button', { name: 'Dismiss', exact: true }).click()
    await expect(why).toHaveCount(0)
  } finally {
    await app.close()
  }
})

test('Quit asks first while something runs in a terminal, and not for an idle shell', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  // Quit asks, as it does for a person: the other specs' apps quit without asking (support.ts).
  const app = await launch(home, { ALTHAR_QUIT_WITHOUT_ASKING: '0' })
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await openTerminal(page)
    await expect(terminalKeys(app, drawer(page))).toBeFocused()
    await page.keyboard.type(GOES_ON.typed)
    const item = line(page).getByRole('listitem').filter({ hasText: 'kestrel' })
    await expect(item).toContainText(GOES_ON.name)

    await app.quit()
    const dialog = page.getByRole('dialog', { name: 'Quit Althar?' })
    await expect(dialog).toContainText('Quitting stops what’s running in a terminal.')
    await page.still()
    await dialog.screenshot({ path: 'test-results/terminal-quit-asks.png' })
    await dialog.getByRole('button', { name: 'Cancel' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(item).toContainText(GOES_ON.name)

    // Ctrl+C in the terminal: the shell is idle again, and Quit doesn't ask.
    await terminalKeys(app, drawer(page)).focus()
    await page.keyboard.press('Control+c')
    await expect(item).not.toContainText(GOES_ON.name)
    // It quits as it is told: a question asked would keep it open.
    await app.quit()
    await app.ended()
  } finally {
    if (app.running()) await app.close().catch(() => undefined)
  }
})
