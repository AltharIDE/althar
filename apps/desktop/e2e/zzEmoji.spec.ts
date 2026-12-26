import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { ELECTRON, launchElectron } from './driver/electron'

for (const scale of [1, 2])
  test(`emoji at ${scale}`, async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    mkdirSync(join(home, 'Projects'))
    const app = await launchElectron(home, {}, { scale })
    const said = await ELECTRON.get(app)!.page.evaluate(() => {
      const out = [`dpr ${devicePixelRatio}`]
      for (const spacing of ['0', '-0.01em'])
        for (const font of [9, 10, 11, 11.5, 12, 12.5, 13, 13.5, 14, 15, 16, 17, 18, 20, 22, 24, 26, 28, 32, 40]) {
          const wide = ['🏦', '🏦🧳📈🛒'].map((text) => {
            const one = document.createElement('span')
            one.textContent = text
            one.style.cssText = `position: fixed; font: 400 ${font}px var(--font); letter-spacing: ${spacing}`
            document.body.append(one)
            const { width } = one.getBoundingClientRect()
            one.remove()
            return width
          })
          out.push(`${spacing} ${font} ${wide.join(' ')}`)
        }
      return out
    })
    for (const line of said) console.log(`EMOJI electron ${scale} ${line}`)
    await app.close()
  })
