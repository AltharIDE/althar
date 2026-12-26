import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { ELECTRON, launchElectron } from './driver/electron'

const SAMPLES: Record<string, string> = {
  arabic: 'متجر العاسوق', arabicMixed: 'إعادة محاولة الدفع عبر checkout مرة', hebrew: 'מכירת כרטיסי מתנה', hebrewMixed: 'שמירת ב-cache (כ-80%)',
  thai: 'บันทึกการเปลี่ยนแปลง', han: '支付接口第一次调用失败', hanMarks: '截图和标志，按新的（颜色）。', kana: 'ギフトカード', hira: 'できるようにして', japanese: 'ギフトカードを販売できるようにして、購入者に', japanese2: 'デプロイ中もセッションを維持し、',
  korean: '파트너마다 환불 요청을 1분에', koreanAlone: '제목을', fullwidth: 'ＡＢＣ１２３', cjkMarks: '「」、。・ー',
  devanagari: 'हिन्दी क्षि', bengali: 'বাংলা', gurmukhi: 'ਪੰਜਾਬੀ', gujarati: 'ગુજરાતી', oriya: 'ଓଡ଼ିଆ', tamil: 'தமிழ்', telugu: 'తెలుగు', kannada: 'ಕನ್ನಡ', malayalam: 'മലയാളം', sinhala: 'සිංහල',
  lao: 'ລາວ', khmer: 'ខ្មែរ', myanmar: 'မြန်မာ', tibetan: 'བོད', georgian: 'ქართული', armenian: 'Հայերեն', ethiopic: 'አማርኛ', cherokee: 'ᏣᎳᎩ', canadian: 'ᐃᓄᒃ', mongolian: 'ᠮᠣᠩ', syriac: 'ܣܘܪܝܝܐ', thaana: 'ދިވެހި', nko: 'ߒߞߏ', tifinagh: 'ⵜⵉⴼ', yi: 'ꆈꌠ', javanese: 'ꦗꦮ', runic: 'ᚠᚢᚦ', ogham: 'ᚁᚂ', gothic: '𐌲𐌿𐍄', braille: '⠃⠗', bopomofo: 'ㄅㄆ', coptic: 'ⲁⲃ',
  arrows: '⇄ ⟶ ↯', maths: '∀∃∮ ⨁ 𝑥', technical: '⌘ ⌥ ⏎', shapes: '◐ ◆ ▣', misc: '☂ ☎ ♠', dingbats: '✔ ✂ ❖', extB: '𠀀𠮷', cards: '🂡', currency: '₿ ₺',
  accents: 'ế ḗ é n̂̃ ñ', zalgo: 'Z̷̢͔a̸l̵g̶o̴', tone: '💱💱🏽', emoji: '🏦🧳📈🛒', family: '👨‍👩‍👧‍👦🏳️‍🌈', latin: 'Refunds',
}

test('faces', async () => {
  test.setTimeout(240_000)
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  const app = await launchElectron(home, {}, {})
  const page = ELECTRON.get(app)!.page
  const cdp = await page.context().newCDPSession(page)
  await cdp.send('DOM.enable')
  await cdp.send('CSS.enable')
  console.log(`FACE languages ${await page.evaluate(() => `${navigator.languages.join()} html=${document.documentElement.lang}`)}`)
  for (const stack of ['--font', '--mono'])
    for (const weight of [400, 500, 650]) {
      await page.evaluate(
        ([samples, family, bold]) => {
          document.querySelector('#zz')?.remove()
          const all = document.createElement('div')
          all.id = 'zz'
          all.style.cssText = `position: fixed; inset: 0; font: ${bold} 13px var(${family}); letter-spacing: 0; white-space: pre`
          for (const [name, text] of Object.entries(samples as Record<string, string>)) {
            const line = document.createElement('div')
            const one = document.createElement('span')
            one.id = `zz-${name}`
            one.textContent = text
            line.append(one)
            all.append(line)
          }
          document.body.append(all)
        },
        [SAMPLES, stack, weight] as const,
      )
      await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))))
      const { root } = await cdp.send('DOM.getDocument', { depth: 0 })
      for (const name of Object.keys(SAMPLES)) {
        const { nodeId } = await cdp.send('DOM.querySelector', { nodeId: root.nodeId, selector: `#zz-${name}` })
        const { fonts } = await cdp.send('CSS.getPlatformFontsForNode', { nodeId })
        const width = await page.evaluate((id) => document.querySelector(`#zz-${id}`)!.getBoundingClientRect().width, name)
        console.log(`FACE ${stack} ${weight} ${name} ${width.toFixed(2)} ${fonts.map((font) => `${font.familyName}/${font.postScriptName}:${font.glyphCount}`).join(' + ')}`)
      }
    }
  await app.close()
})
