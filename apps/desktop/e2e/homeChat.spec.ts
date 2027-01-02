import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * A chat with no project: asked from the home, open in its middle at once, and
 * kept at the side once the person goes back to the place to ask.
 */

test('a chat with no project: asked from the home, open there at once, answered by its lead, and kept at the side', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  const app = await launch(home)
  const page = app.window
  const tabs = page.getByRole('navigation', { name: 'Projects' })
  try {
    await openFirstProject(app, kestrel)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await tabs.getByRole('button', { name: /^Home/ }).click()

    // On the person's own computer, what is asked with no project picked is a chat there.
    await expect(page.getByRole('button', { name: 'Where it goes: No project' })).toBeVisible()
    const ask = page.getByRole('textbox', { name: 'Ask anything' })
    await ask.fill('Hi')
    await ask.press('Enter')

    // Open in the middle at once, under the way back, and first among the chats at the side.
    const back = page.getByRole('button', { name: /^Back to Home/ })
    await expect(back).toBeVisible()
    const chats = page.getByRole('region', { name: 'Chats' })
    await expect(chats.getByRole('button', { name: /^Hi\b/ })).toBeVisible()
    // Its lead answers in its own conversation, signed as itself, not as a coordinator; over it, its title, Pin and its options.
    const middle = page.getByRole('main')
    await expect(middle.getByRole('article').filter({ hasText: 'echo:' })).toBeVisible()
    await expect(middle.getByRole('article', { name: 'Coordinator' })).toHaveCount(0)
    await expect(middle.getByRole('heading', { name: 'Hi', level: 2 })).toBeVisible()
    await expect(middle.getByRole('button', { name: 'Pin' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/home-chat.png' })
    await page.emulate({ colorScheme: 'dark' })
    await page.still()
    await page.screenshot({ path: 'test-results/home-chat-dark.png' })
    await page.emulate({ colorScheme: 'light' })

    // Back home by Escape, from its composer, which took the focus: the place to ask again, and the chat kept at the side.
    await page.keyboard.press('Escape')
    await expect(ask).toBeVisible()
    await expect(chats.getByRole('button', { name: /^Hi\b/ })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/home-ask.png' })

    // Opened again from the side: its options, closed by Escape, which leaves it open; then back by the way over it.
    await chats.getByRole('button', { name: /^Hi\b/ }).click()
    // Its composer has the keys again, as the first time.
    await expect(middle.getByRole('textbox').last()).toBeFocused()
    // What a slash offers there is a conversation's, and nothing of a board, a change or a run, which a chat has none of.
    await page.keyboard.type('/')
    const offered = page.getByRole('listbox', { name: 'Commands' })
    await expect(offered.getByRole('option', { name: /\/rename/ })).toBeVisible()
    await expect(offered.getByRole('option', { name: /\/(scratch|board|change|run)/ })).toHaveCount(0)
    await page.keyboard.press('Backspace')
    await expect(offered).toHaveCount(0)
    await middle.getByRole('button', { name: 'Chat options' }).click()
    await expect(page.getByRole('menuitem', { name: 'Archive' })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/home-chat-options.png' })
    await page.keyboard.press('Escape')
    await expect(page.getByRole('menu', { name: 'Chat options' })).toHaveCount(0)
    await expect(middle.getByRole('heading', { name: 'Hi', level: 2 })).toBeVisible()
    await back.click()
    await expect(ask).toBeVisible()

    // Asked of a project, the words go to its coordinator, in its conversation.
    await page.getByRole('button', { name: 'Where it goes: No project' }).click()
    await page.getByRole('menuitemradio', { name: /^kestrel/ }).click()
    const inKestrel = page.getByRole('textbox', { name: 'Ask anything in kestrel' })
    await inKestrel.fill('What is kestrel for?')
    await inKestrel.press('Enter')
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await expect(page.getByRole('article', { name: 'You' }).filter({ hasText: 'What is kestrel for?' })).toBeVisible()
  } finally {
    await app.close()
  }
})
