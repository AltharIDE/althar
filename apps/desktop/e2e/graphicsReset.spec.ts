import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { mayChange, powershell } from './driver/thisComputer'

/*
 * Windows' graphics device lost under the native app, as a driver that stopped answering and was started again loses it. The device
 * is lost for the app alone, by a d3d11.dll of ours before Windows' own (apps/native/scripts/loseDevice/d3d11.rs): `dxcap -forcetdr`
 * leaves a runner's whole desktop undrawn. Chromium looks for no such library beside itself, and has its own ways.
 */

test.skip(
  !mayChange() || process.platform !== 'win32' || appKind() !== 'native',
  'Windows’ own, for the native app, on a computer thrown away after',
)

const FORWARDED = [
  'D3D11CreateDeviceAndSwapChain',
  'D3D11On12CreateDevice',
  'D3D11CoreCreateDevice',
  'CreateDirect3D11DeviceFromDXGIDevice',
  'CreateDirect3D11SurfaceFromDXGISurface',
]

/** What is on the screen itself, whatever the app says it draws. */
const onScreen = (path: string) => {
  powershell(`
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $all = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $picture = New-Object System.Drawing.Bitmap $all.Width, $all.Height
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($all.Location, [System.Drawing.Point]::Empty, $all.Size)
    $picture.Save('${resolve(path)}')`)
  return path
}

test('is drawn again after its graphics device is lost, and lost once more', async () => {
  const beside = join(dirname(process.env.ALTHAR_NATIVE_APP ?? ''), 'd3d11.dll')
  const made = mkdtempSync(join(tmpdir(), 'althar-d3d11-'))
  execFileSync('rustc', [
    ...['--edition', '2024', '--crate-type', 'cdylib', '--crate-name', 'd3d11', '-O', '--out-dir', made],
    ...FORWARDED.flatMap((name) => ['-C', `link-arg=/EXPORT:${name}=C:\\Windows\\System32\\d3d11.${name}`]),
    join('..', 'native', 'scripts', 'loseDevice', 'd3d11.rs'),
  ])
  copyFileSync(join(made, 'd3d11.dll'), beside)
  try {
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    const trigger = join(made, 'lose')
    const app = await launch(home, { LOSE_DEVICE: trigger })
    const { window: page } = app
    const said = (what: string) => readFileSync(join(home, 'native.log'), 'utf8').split(`LAYER: ${what}`).length - 1
    try {
      await openFirstProject(app, repository(home))
      const settings = page.getByRole('navigation', { name: 'Settings' })
      for (const time of [1, 2]) {
        const devices = said('device made')
        expect(devices).toBeGreaterThan(0)
        onScreen(`test-results/graphics-${time}-before.png`)
        writeFileSync(trigger, '')
        await expect.poll(() => said('device lost')).toBe(time)
        await expect.poll(() => said('device made')).toBeGreaterThan(devices)
        // Another screen of the app's, so what is drawn after isn't what was left from before.
        if (time === 1) await page.keyboard.press('ControlOrMeta+Shift+Comma')
        else
          await page
            .getByRole('button', { name: /^kestrel/ })
            .first()
            .click()
        await expect(settings).toHaveCount(time === 1 ? 1 : 0)
        await page.still()
        onScreen(`test-results/graphics-${time}-after.png`)
        await page.screenshot({ path: `test-results/graphics-${time}-window.png` })
      }
    } finally {
      await app.close()
    }
  } finally {
    rmSync(beside, { force: true })
  }
})
