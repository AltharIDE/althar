import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { waits } from './driver/probe'
import { graphicsReset, keepsWhatItDoes, processOf } from './driver/system'
import { mayChange, powershell } from './driver/thisComputer'

test.skip(!mayChange() || process.platform !== 'win32', 'Windows’ own way, on a computer thrown away after')
const probe = (...said: ReadonlyArray<unknown>) => console.warn('PROBE', appKind(), ...said.map((one) => JSON.stringify(one)))

const asks = (script: string) => {
  try {
    return powershell(`$ErrorActionPreference = 'SilentlyContinue'; ${script} | Out-String -Width 250; exit 0`).slice(0, 3000)
  } catch (error) {
    return String(error).slice(0, 300)
  }
}
const running = () =>
  asks(
    "Get-Process | Where-Object { 'dwm', 'althar-native', 'electron' -contains $_.ProcessName } | Select-Object Id, ProcessName, StartTime, Responding",
  )
const events = () =>
  asks(
    "Get-WinEvent -FilterHashtable @{ LogName = 'System', 'Application'; StartTime = (Get-Date).AddMinutes(-1) } | Select-Object -First 12 ProviderName, Id, Message | Format-List",
  )

test('graphics', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const { window: page } = app
  await openFirstProject(app, repository(home))
  const of = processOf(app)
  probe('process', of, running())
  try {
    probe('reset', graphicsReset())
  } catch (error) {
    probe('reset failed', String(error))
  }
  await waits(6000)
  probe('after', running())
  probe('events', events())
  const answered = await Promise.race([
    page.getByRole('button', { name: 'Run', exact: true }).first().isVisible(),
    waits(30_000).then(() => 'nothing'),
  ])
  probe('answered', answered)
  if (answered === 'nothing') {
    probe('kept', keepsWhatItDoes(of))
    process.kill(of)
    throw new Error('It doesn’t answer')
  }
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  await expect(page.getByRole('navigation', { name: 'Settings' })).toBeVisible()
  const shot = await Promise.race([
    page.screenshot({ path: `test-results/graphics-${appKind()}.png` }).then(() => 'taken'),
    waits(30_000).then(() => 'nothing'),
  ])
  probe('shot', shot)
  if (shot === 'nothing') {
    probe('kept', keepsWhatItDoes(of))
    process.kill(of)
    throw new Error('It isn’t drawn')
  }
  await app.close()
})
