import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { ELECTRON, launchElectron } from './driver/electron'

for (const scale of [1, 1.25, 1.5, 1.75, 2])
  test(`widths at ${scale}`, async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    mkdirSync(join(home, 'Projects'))
    const app = await launchElectron(home, {}, { scale })
    const page = ELECTRON.get(app)!.page
    const said = await page.evaluate(async () => {
      const root = getComputedStyle(document.documentElement)
      const names = [...root].filter((name) => /^--(sans|mono|font)/.test(name)).map((name) => `${name}=${root.getPropertyValue(name)}`)
      const mono = root.getPropertyValue('--mono') || root.getPropertyValue('--font-mono') || 'monospace'
      const out: string[] = [names.join(' | '), `dpr ${devicePixelRatio}`]
      for (const [kind, family] of [['sans', getComputedStyle(document.body).fontFamily], ['mono', mono]] as const) {
        await document.fonts.load(`16px ${family}`)
        for (const font of [10, 11, 11.5, 12, 12.5, 13, 13.5, 14, 14.5, 15, 16, 17, 18, 20, 24, 30]) {
          const wide = [1, 20, 40].map((size) => {
            const input = document.createElement('input')
            input.size = size
            input.style.cssText = `all: unset; position: fixed; font-family: ${family}; font-size: ${font}px`
            document.body.append(input)
            const { width } = input.getBoundingClientRect()
            input.remove()
            return width
          })
          const x = document.createElement('span')
          x.textContent = 'x'.repeat(20)
          x.style.cssText = `position: fixed; font-family: ${family}; font-size: ${font}px`
          document.body.append(x)
          out.push(`${kind} ${font} ${wide.join(' ')} x20 ${x.getBoundingClientRect().width}`)
          x.remove()
        }
      }
      return out
    })
    for (const line of said) console.log(`WIDTH ${scale} ${line}`)
    await app.close()
  })
