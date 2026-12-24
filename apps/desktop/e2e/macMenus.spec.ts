import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { expect, launch } from './driver/driver'
import { menuWords } from './driver/menuWords'

/*
 * A Mac's menu bar, whose Edit menu holds each way of editing a Mac's apps have, by the system's own names
 * (main/windows/menu.ts): a text pasted without its style, and what is selected deleted, among them.
 */

test('holds every way of editing in a Mac’s Edit menu, by the system’s names', async () => {
  test.skip(process.platform !== 'darwin', 'Only a Mac has a menu bar')
  const app = await launch(mkdtempSync(join(tmpdir(), 'althar-e2e-')))
  try {
    const words = (await menuWords(app)).filter((label) => label !== '')
    const at = words.indexOf('Edit')
    expect(words.slice(at, at + 11)).toEqual([
      'Edit',
      'Undo',
      'Redo',
      'Cut',
      'Copy',
      'Paste',
      'Paste and Match Style',
      'Delete',
      'Select All',
      'Substitutions',
      'Speech',
    ])
  } finally {
    await app.close()
  }
})
