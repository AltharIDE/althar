import { spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

const SWITCH = `
import CoreGraphics
import Foundation
setvbuf(stdout, nil, _IONBF, 0)
let main = CGMainDisplayID()
let all = CGDisplayCopyAllDisplayModes(main, [kCGDisplayShowDuplicateLowResolutionModes: true] as CFDictionary) as! [CGDisplayMode]
for one in all { print(one.width, one.height, one.pixelWidth, one.isUsableForDesktopGUI()) }
let sharp = all.filter { $0.pixelWidth == $0.width * 2 && $0.isUsableForDesktopGUI() && $0.width >= 1280 }.min { $0.width < $1.width }
if let sharp { print("TO", sharp.width, sharp.height, CGDisplaySetDisplayMode(main, sharp, nil).rawValue) } else { print("NO SHARP MODE") }
let now = CGDisplayCopyDisplayMode(main)!
print("NOW", now.width, now.height, now.pixelWidth)
import Foundation
Thread.sleep(forTimeInterval: 600)
`

test.beforeAll(async () => {
  test.setTimeout(120_000)
  const at = join(mkdtempSync(join(tmpdir(), 'mode-')), 'mode.swift')
  writeFileSync(at, SWITCH)
  const switching = spawn('swift', [at], { stdio: ['ignore', 'pipe', 'inherit'] })
  // The mode is its maker's: it goes back as that ends.
  await new Promise<void>((done) => {
    let said = ''
    switching.stdout.on('data', (words) => {
      said += String(words)
      if (/NOW .*\n/.test(said)) {
        console.log(`SCREEN ${said}`)
        done()
      }
    })
    switching.on('exit', () => done())
    setTimeout(() => {
      console.log(`SCREEN ${said}`)
      done()
    }, 60_000).unref()
    void Promise.resolve()
  })
  await new Promise((done) => setTimeout(done, 3000))
})

for (const look of ['light', 'dark'] as const)
 test(`the app icons, the Dock’s preview and the apps files open in, ${look}`, async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: look }))
  const app = await launch(home, { ALTHAR_QUIET: '0' }, { scheme: 'system', scale: 2 })
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    const nav = page.getByRole('navigation', { name: 'Settings' })
    await nav.waitFor()
    const main = page.getByRole('main')
    await nav.getByRole('button', { name: 'Appearance' }).click()
    const icons = main.getByRole('radiogroup', { name: 'App icon' })
    await icons.waitFor()
    await icons.scrollIntoViewIfNeeded()
    await page.still()
    await page.screenshot({ path: `test-results/icons-${app.kind}-${look}-appearance.png` })
    for (const button of await nav.getByRole('button').all()) {
      const name = (await button.textContent()) ?? ''
      if (!/editor/i.test(name)) continue
      await button.click()
      await new Promise((done) => setTimeout(done, 3000))
      await page.still()
      await page.screenshot({ path: `test-results/icons-${app.kind}-${look}-${name.replace(/\W+/g, '-')}.png` })
    }
    console.log('SECTIONS ' + (await Promise.all((await nav.getByRole('button').all()).map((one) => one.textContent()))).join(' | '))
  } finally {
    await app.close()
  }
})
