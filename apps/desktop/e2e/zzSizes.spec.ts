import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { ELECTRON, launchElectron } from './driver/electron'

for (const scale of [1, 2])
  test(`sizes at ${scale}`, async () => {
    test.setTimeout(120_000)
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    mkdirSync(join(home, 'Projects'))
    const app = await launchElectron(home, {}, { scale })
    const said = await ELECTRON.get(app)!.page.evaluate(() => {
      const out: string[] = []
      const wide = (text: string, font: number, weight: number, family = 'var(--font)') => {
        const one = document.createElement('span')
        one.textContent = text
        one.style.cssText = `position: fixed; font: ${weight} ${font}px ${family}; letter-spacing: 0; white-space: pre`
        document.body.append(one)
        const { width } = one.getBoundingClientRect()
        one.remove()
        return width
      }
      for (let font = 8; font <= 48; font += 0.25) out.push(`emoji ${font} ${wide('🏦', font, 400)}`)
      for (const [name, text, family] of [
        ['han', '支付接口第一次调用', undefined], ['kana', 'できるようにして', undefined], ['korean', '제목을제목을', undefined], ['arabic', 'العاسوق', undefined],
        ['hebrew', 'מכירת', undefined], ['thai', 'บันทึก', undefined], ['system', 'Refunds and more', 'system-ui'], ['keys', '⌘⏎', undefined], ['arrow', '⇄⇄⇄⇄', undefined],
        ['monoArabic', 'العاسوق', 'var(--mono)'], ['devanagari', 'हिन्दी', undefined],
      ] as const)
        for (const weight of [400, 500, 650])
          out.push(`${name} ${weight} ${[9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 24, 28, 32, 40].map((font) => `${font}:${(wide(text, font, weight, family) / font).toFixed(4)}`).join(' ')}`)
      return out
    })
    for (const line of said) console.log(`SIZE ${scale} ${line}`)
    await app.close()
  })
