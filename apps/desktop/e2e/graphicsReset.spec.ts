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

test('graphics', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const { window: page } = app
  await openFirstProject(app, repository(home))
  const of = processOf(app)
  probe(
    'process',
    of,
    powershell(
      'Get-Process dwm, althar-native, electron -ErrorAction SilentlyContinue | Select-Object Id, ProcessName, StartTime, Responding | Out-String',
    ),
  )
  try {
    probe('reset', graphicsReset())
  } catch (error) {
    probe('reset failed', String(error))
  }
  await waits(6000)
  probe(
    'after',
    powershell(
      'Get-Process dwm, althar-native, electron -ErrorAction SilentlyContinue | Select-Object Id, ProcessName, StartTime, Responding | Out-String',
    ),
  )
  probe(
    'events',
    powershell(
      'Get-WinEvent -FilterHashtable @{LogName="System","Application"; StartTime=(Get-Date).AddMinutes(-1)} | Select-Object -First 12 ProviderName, Id, Message | Format-List | Out-String',
    ).slice(0, 2500),
  )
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
