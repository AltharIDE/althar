import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * Dictation with the real speech model, in the built app: a recording plays
 * into the window's microphone, and the speech process writes it down with
 * sherpa-onnx. The model is 670 MB, so it runs only when asked:
 * ALTHAR_REAL_SPEECH names a folder holding the model's folder
 * (parakeet-tdt-0.6b-v3-int8, with ready.json in it), ALTHAR_REAL_VOICE a
 * recording of someone speaking (WAV), ALTHAR_REAL_WORDS what should be
 * written (a pattern), and ALTHAR_REAL_FIRST what shows of it while they
 * still speak. The project's code has `RefundLedger`, `useEffect` and
 * `idempotencyKey`, so a recording that says them shows them spelt as the
 * code spells them.
 */

const models = process.env.ALTHAR_REAL_SPEECH
const voice = process.env.ALTHAR_REAL_VOICE
const words = process.env.ALTHAR_REAL_WORDS ?? ''
const first = process.env.ALTHAR_REAL_FIRST ?? words

test.skip(models === undefined || voice === undefined, 'Set ALTHAR_REAL_SPEECH and ALTHAR_REAL_VOICE to run it with the real model')

test('writes down a real voice with the real model', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-speech-'))
  const kestrel = repository(home, 'kestrel')
  mkdirSync(join(kestrel, 'src'))
  writeFileSync(join(kestrel, 'src', 'RefundLedger.ts'), 'export class RefundLedger {\n  idempotencyKey = ""\n  useEffect() {}\n}\n')
  execFileSync('git', ['add', '.'], { cwd: kestrel })
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@a.test', 'commit', '-q', '-m', 'Ledger'], { cwd: kestrel })
  mkdirSync(join(home, 'profile', 'speech'), { recursive: true })
  symlinkSync(join(models ?? '', 'parakeet-tdt-0.6b-v3-int8'), join(home, 'profile', 'speech', 'parakeet-tdt-0.6b-v3-int8'))
  // The recording, played into the microphone once, then silence.
  const app = await launch(home, { ALTHAR_FAKE_MICROPHONE: '1' }, { voice: voice ?? '' })
  const page = app.window
  try {
    await openFirstProject(app, kestrel)
    const box = page.getByRole('textbox', { name: /^Tell .* something/ })
    await page.getByRole('button', { name: 'Dictate', exact: true }).click()
    const stop = page.getByRole('button', { name: /^Stop dictating/ })
    // Words show as they are said.
    await expect(page.getByText(new RegExp(first, 'i')).first()).toBeVisible()
    await page.screenshot({ path: 'test-results/dictation-real-live.png', animations: 'disabled' })
    // Live decoding can take longer than ten seconds to show its first words on a busy machine.
    await expect(stop).toHaveAccessibleName(/^Stop dictating, (?:0:[1-5]\d|[1-9]:\d\d)$/)
    await stop.click()
    await expect(box).toHaveValue(new RegExp(words))
    await page.screenshot({ path: 'test-results/dictation-real.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})
