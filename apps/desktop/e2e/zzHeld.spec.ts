import { spawn } from 'node:child_process'
import { readFileSync, mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, showPanes, startTask, toConversation } from './driver/flows'

/*
 * Memory critical (ALTHAR_FAKE_PRESSURE), one agent may work of the person's
 * three: Up next says which tasks that holds back and until when, and how
 * many may work, which opens This Mac; the one held there starts anyway from
 * its row, and the other's own view says the same.
 */

for (let again = 0; again < 45; again++)
  test(`${again} the slider keeps what was pressed`, async () => {
    test.setTimeout(480_000)
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    const projects = join(home, 'Projects')
    mkdirSync(projects)
    const app = await launch(home, { ALTHAR_FAKE_PRESSURE: 'memory' })
    const page = app.window
    let lost = 0
    const load = again % 2 === 0 ? [] : [0, 1].map(() => spawn(process.execPath, ['-e', 'for (;;);']))
    try {
      await page.setSize(1440, 900)
      await openFirstProject(app, repository(projects))
      const settings = page.getByRole('dialog', { name: 'Quick settings' })
      const slider = settings.getByRole('slider', { name: 'Agents at once' })
      const at = () => slider.getAttribute('aria-valuenow')
      for (let round = 0; round < 1; round++) {
        await page.getByRole('button', { name: /^Althar settings/ }).click()
        await slider.focus()
        const from = await at()
        const seen: Array<string> = []
        for (const [key, n] of [['Home', '1'], ['ArrowRight', '2'], ['ArrowRight', '3']] as const) {
          await page.keyboard.press(key)
          const by = Date.now() + 4000
          let now = await at()
          while (now !== n && Date.now() < by) now = await at()
          seen.push(`${key} ${now}`)
          if (now !== n) {
            lost++
            const focused = await expect(slider).toBeFocused({ timeout: 1000 }).then(() => true, () => false)
            const log = readFileSync(join(home, 'profile', 'logs', 'runtime.log'), 'utf8').split('\n').filter((line) => line.includes('agentsAtOnce')).slice(-4)
            console.log(`LOST round ${round} from ${from}: ${seen.join(', ')}; focused ${focused}; ${log.join(' | ')}`)
            break
          }
        }
        await new Promise((r) => setTimeout(r, 400))
        const rest = await at()
        if (rest !== '3') console.log(`REST round ${round} at ${rest}: ${seen.join(', ')}`)
        await page.keyboard.press('Escape')
        await expect(settings).toHaveCount(0)
      }
      console.log(`ROUNDS 1, lost ${lost}`)
    } finally {
      for (const one of load) one.kill()
      await app.close()
    }
  })
