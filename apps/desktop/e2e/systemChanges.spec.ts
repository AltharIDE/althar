import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, appKind, expect, launch, type Win } from './driver/driver'
import { waits, within } from './driver/probe'
import { openFirstProject, say, shown, startTask, toConversation } from './driver/flows'
import {
  clockMoves,
  graphicsReset,
  macWindow,
  networkGoes,
  processOf,
  retina,
  scaleSteps,
  secondScreen,
  setScaleStep,
  textSize,
  windowsSleeps,
} from './driver/system'
import { mayChange, powershell } from './driver/thisComputer'

/*
 * What happens to a computer while Althar is open on it: its clock put off, its network gone, asleep, its graphics device lost,
 * its screen at another scale, another one beside it.
 */

test.skip(!mayChange() || process.platform === 'linux', 'macOS’ and Windows’ own ways, on a computer thrown away after')
const MAC = process.platform === 'darwin'

const opened = async (env: Record<string, string> = {}) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, env)
  await openFirstProject(app, repository(home))
  return app
}
const shot = (page: Win, name: string) => page.screenshot({ path: `test-results/${name}-${appKind()}.png` })
const probe = (...said: ReadonlyArray<unknown>) =>
  console.warn('PROBE', appKind(), ...said.map((one) => (typeof one === 'string' ? one : JSON.stringify(one))))
const tries = <A>(what: () => A): A | string => {
  try {
    return what()
  } catch (error) {
    return `failed: ${String(error).slice(0, 900)}`
  }
}
const texts = async (page: Win) => {
  const found = page.getByText(/ago$|just now|yesterday/i).filter({ visible: true })
  const said: Array<string | null> = []
  for (let at = 0; at < (await found.count()); at += 1) said.push(await found.nth(at).textContent())
  return said
}
const measured = async (page: Win) => ({
  run: await page.getByRole('button', { name: 'Run', exact: true }).first().boundingBox(),
  close: await page
    .getByRole('button', { name: /^(Close Home|Althar settings)$/ })
    .first()
    .boundingBox(),
})
/** The app still answers. */
const answers = async (app: App) => {
  const { window: page } = app
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  await expect(page.getByRole('navigation', { name: 'Settings' })).toBeVisible()
  await page
    .getByRole('button', { name: /^kestrel/ })
    .first()
    .click()
  await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
}

test('clock', async () => {
  const app = await opened()
  const { window: page } = app
  try {
    await say(page, 'Hello there.')
    await expect(shown(page, /^just now$/).first()).toBeVisible()
    clockMoves(3)
    try {
      await waits(5000)
      probe('clock +3', await texts(page))
      await waits(65000)
      probe('clock +3 a minute on', await texts(page))
      await shot(page, 'clock-on')
      await say(page, 'And later.')
      await waits(4000)
      probe('said later', await texts(page))
    } finally {
      clockMoves(-3)
    }
    await waits(65000)
    probe('clock back', await texts(page))
    await shot(page, 'clock-back')
    await answers(app)
  } finally {
    await app.close()
  }
})

test('network', async () => {
  test.skip(!MAC, 'the runner is heard through it')
  const app = await opened()
  const { window: page } = app
  try {
    const offline = page.getByRole('status').filter({ hasText: /^Offline$/ })
    const at = Date.now()
    const back = networkGoes()
    try {
      const said = await within(20_000, () => offline.isVisible())
      probe('offline', said, Date.now() - at)
      await shot(page, 'network-gone')
    } finally {
      back()
    }
    const after = Date.now()
    await expect(offline).toHaveCount(0)
    probe('online after', Date.now() - after)
    await answers(app)
  } finally {
    await app.close()
  }
})

test('sleep', async () => {
  test.skip(MAC, 'only the kernel tells a Mac’s programs')
  const app = await opened({ ALTHAR_TEST_COMPUTER: '1' })
  const { window: page } = app
  try {
    await startTask(page, 'Verify the desktop report')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await say(page, '[lead:computer] Verify the report using Writer and Reader.')
    await expect(page.getByRole('region', { name: 'Computer use' }).getByRole('button', { name: 'Allow for this turn' })).toBeVisible()
    probe('told', windowsSleeps(processOf(app), true))
    const said = await within(15_000, () => page.getByText('The computer went to sleep.').first().isVisible())
    probe('stopped', said)
    windowsSleeps(processOf(app), false)
    await shot(page, 'sleep')
  } finally {
    await app.close()
  }
})

test('text size', async () => {
  test.skip(MAC, 'a Mac says it to each app alone')
  const app = await opened()
  try {
    probe('before', await measured(app.window))
    textSize(150)
    try {
      await waits(6000)
      probe('text 150', await measured(app.window))
      await shot(app.window, 'text')
    } finally {
      textSize(100)
    }
    await answers(app)
  } finally {
    await app.close()
  }
})

test('scale', async () => {
  const app = await opened()
  const { window: page } = app
  try {
    probe('before', await measured(page))
    if (MAC) {
      probe(
        'retina',
        tries(() => retina(true)),
      )
      await waits(4000)
      probe('at 2', await measured(page), macWindow(processOf(app)))
      await shot(page, 'scale')
      probe(
        'back',
        tries(() => retina(false)),
      )
      await waits(4000)
    } else {
      const steps = tries(scaleSteps)
      probe('steps', steps)
      if (typeof steps !== 'string') {
        const [least = 0, now = 0, most = 0] = steps
        probe(
          'set',
          tries(() => setScaleStep(now < most ? now + 1 : least)),
        )
        await waits(4000)
        probe('at', await measured(page), tries(scaleSteps))
        await shot(page, 'scale')
        probe(
          'back',
          tries(() => setScaleStep(now)),
        )
        await waits(4000)
      }
    }
    probe('after', await measured(page))
    await answers(app)
    await shot(page, 'scale-back')
  } finally {
    await app.close()
  }
})

test('second screen', async () => {
  test.skip(!MAC, 'Windows takes a driver for one')
  const app = await opened()
  try {
    const process = processOf(app)
    probe(
      'at',
      tries(() => macWindow(process)),
    )
    const second = await secondScreen().catch(String)
    probe('second', typeof second === 'string' ? second : second.at)
    if (typeof second === 'string') return
    try {
      const [, , x = 0, y = 0] = second.at.split(' ').map(Number)
      probe(
        'moved',
        tries(() => macWindow(process, [x + 60, y + 60])),
      )
      await waits(2000)
      await shot(app.window, 'second')
    } finally {
      second.unplug()
    }
    await waits(5000)
    probe(
      'unplugged',
      tries(() => macWindow(process)),
    )
    await shot(app.window, 'second-gone')
    await answers(app)
  } finally {
    await app.close()
  }
})

test('graphics', async () => {
  test.skip(MAC, 'a Mac has no way to ask for it')
  probe(
    'cards',
    tries(() => powershell('Get-CimInstance Win32_VideoController | Select-Object Name, Status | Out-String')),
  )
  const app = await opened()
  const { window: page } = app
  try {
    probe('reset', tries(graphicsReset))
    await waits(5000)
    probe(
      'events',
      tries(() =>
        powershell(
          "Get-WinEvent -FilterHashtable @{LogName='System'; StartTime=(Get-Date).AddMinutes(-2)} | Where-Object { $_.ProviderName -match 'Display|dxg' } | Format-List | Out-String",
        ),
      ),
    )
    await answers(app)
    await shot(page, 'graphics')
    probe(
      'log',
      tries(() =>
        execFileSync('findstr', ['/S', '/I', 'DirectX', join(tmpdir(), 'althar-e2e-*native.log')], { encoding: 'utf8' }).slice(-1500),
      ),
    )
  } finally {
    await app.close()
  }
})
