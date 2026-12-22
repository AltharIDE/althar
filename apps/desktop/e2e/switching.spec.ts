import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { openFirstProject, say, startTask } from './driver/flows'

/*
 * Going back to a project's tab, once it has been open, is instant: the
 * window shows the screen it kept (`KeptScreens`), the very one the person
 * left, never the outline of one being read, scrolled where they left it,
 * with what they were writing still in the composer. Shown while the runtime
 * is held, as one too busy to answer would be, it can only be what the
 * window had: a screen that needed the runtime first would wait, and its
 * outline show. For a project with a long conversation and a board of tasks.
 */

/** What the outline of a conversation being read is called, as `ThreadPending` and the project's own say. */
const READING = 'Reading the conversation'

/** The project's conversation that shows. */
const conversation = (window: Win) => window.getByRole('region', { name: 'Conversation', exact: true }).filter({ visible: true })

test('going back to an open project shows the screen it kept, where the person left it, without reading it again', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  const halyard = repository(home, 'halyard')
  const app = await launch(home)
  const tabs = app.window.getByRole('navigation', { name: 'Projects' })
  const box = app.window.getByRole('textbox', { name: /^(Tell .* something|Add to the queue)/ })
  try {
    await openFirstProject(app, kestrel)
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()

    // A busy board, and a long conversation with the coordinator.
    for (const title of ['Add a retry to checkout', 'Name the limits better', 'Log the refunds']) await startTask(app.window, title)
    const said = 16
    for (let n = 1; n <= said; n += 1) {
      await say(app.window, `Message ${n}: ${'what the person says about the checkout and its retries, at some length. '.repeat(6)}`)
      await expect(
        conversation(app.window)
          .getByRole('article', { name: 'Coordinator' })
          .filter({ hasText: `Message ${n}:` })
          .last(),
      ).toBeVisible()
      await expect(conversation(app.window)).not.toHaveAttribute('aria-busy', 'true')
    }
    // Every message answered: nothing queued, and no turn running. The composer's queue is the one that says so: a kept
    // screen's board, hidden or beside the conversation, says "Nothing queued" of its own whether a message waits or not.
    await expect(app.window.getByRole('region', { name: /^(Queued|\d+ queued)$/ })).toHaveCount(0)
    await expect(conversation(app.window)).not.toHaveAttribute('aria-busy', 'true')
    await expect(conversation(app.window)).toContainText(`Message ${said}:`)

    // Another project, in a tab of its own, with a conversation of its own.
    await app.window.keyboard.press('ControlOrMeta+n')
    await app.window.getByRole('textbox', { name: 'Name' }).fill('halyard')
    await app.window
      .getByRole('radiogroup', { name: 'Where its code comes from' })
      .getByRole('radio', { name: /^A folder/ })
      .click()
    await app.chooseFolder(halyard)
    await app.window.getByRole('button', { name: 'Choose a folder…' }).click()
    await expect(app.window.getByRole('region', { name: 'Its folders' }).getByText('halyard', { exact: true })).toBeVisible()
    await app.window.getByRole('button', { name: /^Create halyard/ }).click()
    await expect(app.window.getByRole('heading', { name: 'halyard', level: 1 })).toBeVisible()
    await say(app.window, 'Halyard first words')
    await expect(
      conversation(app.window).getByRole('article', { name: 'Coordinator' }).filter({ hasText: 'Halyard first words' }),
    ).toBeVisible()
    await expect(conversation(app.window)).not.toHaveAttribute('aria-busy', 'true')

    // Back on kestrel: said one more thing, then scrolled up, with something half written, as the person leaves it.
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await say(app.window, `More: ${'and another thing. '.repeat(10)}`)
    await expect(
      conversation(app.window).getByRole('article', { name: 'Coordinator' }).filter({ hasText: 'More: and another thing.' }),
    ).toBeVisible()
    await expect(conversation(app.window)).not.toHaveAttribute('aria-busy', 'true')
    await app.window.scrollTo(400)
    await expect.poll(() => app.window.scrolled()).toBe(400)
    await box.fill('Half a thought about')
    const left = await conversation(app.window).held()
    await tabs.getByRole('button', { name: /^halyard/ }).click()
    await expect(app.window.getByRole('heading', { name: 'halyard', level: 1 })).toBeVisible()
    await expect(conversation(app.window)).toContainText('Halyard first words')

    // Back to kestrel with the runtime held: what shows is what the window kept, the conversation the person left.
    const outlined = await app.window.watch(READING)
    const release = await app.window.holdRuntime()
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    // The same conversation is visible at the same scroll position while the runtime cannot answer.
    expect(await left()).toBe(true)
    await expect(box).toHaveValue('Half a thought about')
    expect(await app.window.scrolled()).toBe(400)
    // The runtime answers again, and the kept screen catches up from there: still the one the person left, and never the outline.
    await release()
    await expect(conversation(app.window)).not.toHaveAttribute('aria-busy', 'true')
    expect(await left()).toBe(true)
    expect(await outlined()).toBe(false)

    // What a kept screen costs: the window's memory with kestrel's kept, hidden, while halyard shows, and once its tab is
    // closed. Said, to read; how much is the performance run's to judge, not this test's.
    await tabs.getByRole('button', { name: /^halyard/ }).click()
    await expect(app.window.getByRole('heading', { name: 'halyard', level: 1 })).toBeVisible()
    const withKestrel = await app.window.memory()
    await tabs.getByRole('button', { name: 'Close kestrel' }).click()
    await expect(app.window.getByRole('region', { name: 'Conversation', exact: true })).toHaveCount(1)
    const without = await app.window.memory()
    process.stdout.write(`memory with kestrel kept: ${JSON.stringify(withKestrel)}; its tab closed: ${JSON.stringify(without)}\n`)
  } finally {
    await app.close()
  }
})
