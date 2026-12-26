import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, projectSettings } from './driver/flows'
import { NATIVE } from './driver/native'

test('what takes the focus from a field that stays open', async () => {
  test.setTimeout(900_000)
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  const app = await launch(home)
  const page = app.window
  const ask = NATIVE.get(app)!
  let shut = 0
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    await projectSettings(page, 'Running')
    await page.getByRole('list', { name: 'Setup and teardown' }).getByRole('button', { name: /^kestrel/ }).click()
    const files = page.getByRole('region', { name: 'Copied in from your checkout' })
    const commands = page.getByRole('region', { name: 'Then it runs, in order' })
    const look = async () => {
      const t = (await ask('tree')) as any
      const field = t.elements.filter((e: any) => /input/.test(e.role ?? '') && /^Add a/.test(e.label ?? e.name ?? ''))
      const held = t.elements.filter((e: any) => e.focused).map((e: any) => `${e.role}:${e.label ?? e.name}`)
      return `${t.active ? 'active' : 'INACTIVE'} ${field.length === 1 ? (field[0].focused ? 'has' : 'WITHOUT') : 'SHUT'} [${held}]`
    }
    for (let n = 0; n < Number(process.env.ROUNDS ?? 30); n++) {
      for (const [region, name, lines] of [
        [commands, 'Add a command', ['one', 'two']],
        [files, 'Add a file', ['.env', '.env.local', '../secrets.env']],
      ] as const) {
        await region.getByRole('button', { name }).click()
        const field = region.getByRole('textbox', { name })
        for (const line of lines) {
          await field.fill(line)
          await ask('key enter')
          const from = Date.now()
          const seen: Array<string> = []
          while (Date.now() - from < 500) {
            const now = await look()
            if (seen.at(-1)?.split(' @')[0] !== now) seen.push(`${now} @${Date.now() - from}`)
          }
          if (seen.length > 1 || !seen[0]?.startsWith('active has')) console.log('FOCUS', n, line, seen.join(' | '))
          if (seen.at(-1)?.includes('SHUT')) {
            shut++
            break
          }
        }
        if ((await field.count()) > 0) await ask('key escape')
        await expect(field).toHaveCount(0)
      }
      // Handed back, so each round begins with nothing set up.
      await page.getByRole('button', { name: 'Let an agent record it again' }).click()
      await page.getByRole('button', { name: 'Clear it' }).click()
    }
    console.log('FOCUS shut', shut)
  } finally {
    await app.close()
  }
})
