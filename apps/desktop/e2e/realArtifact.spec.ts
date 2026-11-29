import { copyFileSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { _electron as electron, expect, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { displaySwitches, mainWindow, openMadeProject, say, still, toFirstProject } from './support'

/*
 * An artifact's own chat, on a real agent, looking at what it draws: the
 * coordinator starts an artifact, its chat draws a canvas of boards and looks
 * at each board with canvas_look, which Althar draws headless, before it
 * publishes. No window shows but Althar's own, and the chat starts no server
 * or browser of its own. It uses the agent's own sign-in on this machine, so
 * it runs only when asked: ALTHAR_REAL_AGENT=claude-code.
 */

const agent = process.env.ALTHAR_REAL_AGENT
const names: Record<string, string> = { 'claude-code': 'Claude Code', codex: 'Codex' }

interface Made {
  readonly id: number
  readonly at: number
  shown: boolean
  url: string
}

test.skip(agent === undefined, 'Set ALTHAR_REAL_AGENT to run it against a real agent')

/** The agent's first model, from every model, by agent, in the picker whose button `picker` names. */
const firstModelOf = async (page: Page, picker: RegExp, name: string) => {
  await page.getByRole('button', { name: picker }).click()
  await page.getByRole('button', { name: /All models/ }).click()
  const models = page.getByRole('dialog')
  await models.getByRole('radio', { name: new RegExp(`^${name}`) }).click()
  await models.getByRole('button', { name: /^Use / }).first().click()
}

test('an artifact’s chat looks at its boards headless before it publishes', async () => {
  test.setTimeout(560_000)
  const name = names[agent ?? ''] ?? agent ?? ''
  const home = mkdtempSync(join(tmpdir(), 'althar-real-artifact-'))
  const repo = repository(home)
  // The app runs as itself, with its own git, not the shell's (support.ts, launch).
  const env = Object.fromEntries(
    Object.entries(process.env).filter(
      ([key]) => !['ALTHAR_FAKE_AGENTS', 'ELECTRON_RUN_AS_NODE', 'ALTHAR_NATIVE_KEYRING'].includes(key) && !key.startsWith('GIT_'),
    ),
  )
  const app = await electron.launch({
    args: [join(import.meta.dirname, '..'), ...displaySwitches],
    env: {
      ...env,
      ALTHAR_PROFILE: join(home, 'profile'),
      ALTHAR_WORKTREES: join(home, 'worktrees'),
      ALTHAR_CODE_HOME: home,
      ALTHAR_QUIT_WITHOUT_ASKING: '1',
    },
  })
  try {
    // Every window Althar's main process makes from here on, and whether it ever shows: a screenshot's is made, never shown.
    await app.evaluate(({ app: electronApp }) => {
      const made: Array<Made> = []
      ;(globalThis as { madeWindows?: typeof made }).madeWindows = made
      electronApp.on('browser-window-created', (_event, window) => {
        const one = { id: window.id, at: Date.now(), shown: window.isVisible(), url: '' }
        made.push(one)
        window.on('show', () => {
          one.shown = true
        })
        window.webContents.on('did-start-navigation', (details) => {
          one.url ||= details.url
        })
      })
    })
    await app.evaluate(({ dialog }, chosen) => {
      dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [chosen] })) as typeof dialog.showOpenDialog
    }, repo)
    const page = await mainWindow(app)
    await toFirstProject(page)
    await page.getByRole('button', { name: /Choose a folder/ }).click()
    await expect(page.getByRole('checkbox', { name: /meridian/ })).toBeChecked()
    await still(page)
    await page.getByRole('button', { name: /Make the project/ }).click()
    await openMadeProject(page)
    await expect(page.getByRole('heading', { name: 'meridian', level: 1 })).toBeVisible()

    await firstModelOf(page, /^Coordinator:/, name)
    const asked = Date.now()
    await say(
      page,
      `Start an artifact titled "Sign-in screens", led by ${name} with its first model: a canvas of boards of one simple sign-in screen, a Phone board at 390 by 844 and a Desktop board at 1440 by 900. Its chat should check how each board looks before it publishes. Don't draw it yourself.`,
    )

    // Its chat draws it and publishes it: the canvas's first version, in the store.
    const store = () => new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    await expect
      .poll(
        () => {
          const db = store()
          try {
            return (db.prepare(`SELECT count(*) AS n FROM canvas_versions`).get() as { n: number }).n
          } finally {
            db.close()
          }
        },
        { timeout: 460_000, intervals: [5_000] },
      )
      .toBeGreaterThan(0)
    const db = store()
    const calls = (() => {
      try {
        return db
          .prepare(
            `SELECT i.content FROM thread_items i JOIN threads t ON t.id = i.thread_id JOIN tasks k ON k.id = t.task_id
             WHERE k.artifact_chat = 1 AND i.kind = 'tool_call' ORDER BY i.sequence`,
          )
          .all() as Array<{ content: string }>
      } finally {
        db.close()
      }
    })()
    const said = calls.map((call) => JSON.parse(call.content) as Record<string, unknown>)
    writeFileSync('test-results/real-artifact-calls.json', JSON.stringify(said, null, 2))
    const words = JSON.stringify(said)
    // Before its first publish, it looked at both boards with Althar's own drawing, each at its own size, and at nothing else.
    const published = said.findIndex((call) => String(call.title).endsWith('canvas_publish'))
    expect(published).toBeGreaterThan(0)
    const looked = said
      .slice(0, published)
      .filter((call) => String(call.title).endsWith('canvas_look') && call.status === 'completed')
      .flatMap((call) => (call.pictures ?? []) as Array<{ width: number; height: number }>)
      .map((picture) => `${picture.width}×${picture.height}`)
    expect(looked).toEqual(expect.arrayContaining(['390×844', '1440×900']))
    // And never with a server or a browser of its own. The calls are the record of that: the window hook below sees only
    // Althar's own windows, not a browser another process would open.
    expect(words).not.toMatch(/http\.server|browser_navigate|browser_take_screenshot|chrome/i)
    // What it saw: the pictures canvas_look gave it, from Althar's store.
    const seen = said.flatMap((call) =>
      String(call.title).endsWith('canvas_look') ? ((call.pictures ?? []) as Array<{ sha256: string; width: number }>) : [],
    )
    expect(seen.length).toBeGreaterThan(0)
    for (const [index, picture] of seen.entries())
      copyFileSync(
        join(home, 'profile', 'artifacts', picture.sha256.slice(0, 2), picture.sha256),
        `test-results/real-artifact-seen-${index + 1}-${picture.width}.png`,
      )
    // Windows made after the person asked, a preview's each: none ever showed.
    const made = await app.evaluate(() => (globalThis as { madeWindows?: Array<Made> }).madeWindows ?? [])
    writeFileSync('test-results/real-artifact-windows.json', JSON.stringify(made, null, 2))
    const since = made.filter((one) => one.at >= asked)
    expect(since.length).toBeGreaterThanOrEqual(seen.length)
    expect(since.filter((one) => one.shown)).toEqual([])
    await page.screenshot({ path: `test-results/real-artifact-${agent}.png`, scale: 'css' })
  } finally {
    await app.close()
  }
})
