import { mkdirSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'

import { budget } from '@althar/testing/budget'
import { test } from '@playwright/test'

/*
 * What the window shows and says before each thing a spec does to it, kept where `ALTHAR_E2E_STEPS` says, for the two
 * apps to be held to each other step by step (apps/native/conformance/steps). Not set, a spec does what it does alone.
 *
 * A step is `<folder>/<app>/<spec>~<line>/<number>-<what it does>`, a picture (`.png`) and what a screen reader reads
 * (`.txt`).
 */

const ROOT = process.env.ALTHAR_E2E_STEPS

let of = ''
let count = 0
/** A step is being read, which itself goes through the driver. */
let reading = false

export interface Shown {
  readonly still: () => Promise<unknown>
  readonly screenshot: (path: string) => Promise<unknown>
  readonly aloud: () => Promise<ReadonlyArray<string>>
}

/** Keeps what the window shows and says before `what`. */
export const step = async (what: string, { still, screenshot, aloud }: Shown): Promise<void> => {
  if (ROOT === undefined || reading) return
  const info = test.info()
  const id = `${basename(info.file, '.spec.ts')}~${info.line}`
  if (id !== of) [of, count] = [id, 0]
  const folder = join(ROOT, process.env.ALTHAR_E2E_APP ?? 'electron', id)
  const path = join(folder, `${String(count++).padStart(3, '0')}-${what.replaceAll(/\W+/g, '_').slice(0, 40)}`)
  mkdirSync(folder, { recursive: true })
  reading = true
  const read = async () => {
    await still()
    await screenshot(`${path}.png`)
    writeFileSync(`${path}.txt`, `${(await aloud()).join('\n')}\n`)
  }
  try {
    // A window that goes as it is read has nothing more to keep: the spec goes on, and says it if that is a fault.
    // One that never rests is given up.
    const late = new Promise((done) => AbortSignal.timeout(budget.small).addEventListener('abort', done))
    await Promise.race([read().catch(() => {}), late])
  } finally {
    reading = false
  }
}

/** Whether steps are kept, for what is only done for them. */
export const keepsSteps = ROOT !== undefined

/** The theme and the size every window is given as it opens, for steps kept in others than the specs' own: `dark`, `880x600`. */
export const look = (() => {
  const asked = (process.env.ALTHAR_E2E_LOOK ?? '').split(',').filter((one) => one !== '')
  const size = asked.map((one) => /^(\d+)x(\d+)$/.exec(one)).find((one) => one !== null)
  return {
    dark: asked.includes('dark'),
    size: size == null ? undefined : ([Number(size[1]), Number(size[2])] as const),
  }
})()
