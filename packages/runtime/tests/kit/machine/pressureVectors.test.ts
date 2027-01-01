import { vectors } from '@althar/testing/vectors'
import { describe, it } from 'vitest'

import { PressureAdmission, type PressureReading } from '../../../src/kit/machine/resourcePressure'

/*
 * How many agents may work as a computer is short of memory or cores and well again, reading after reading, for the Rust
 * to let as many work and say the same why (apps/runtime/crates/kit/tests/machine/pressure.rs): hours made by a seed, in
 * which the computer stays as it is for a while, then changes, and now and then can't be read, sleeps or starts over.
 */

const kept = vectors(new URL('../../../../../apps/runtime/crates/kit/tests/vectors/pressure.json', import.meta.url))

/** Numbers from 0 to 1, the same each run. */
const randomBy = (seed: number) => () => {
  seed = (Math.imul(seed, 1_103_515_245) + 12_345) >>> 0
  return (seed >>> 8) / 2 ** 24
}

type Mood = Pick<PressureReading, 'pressure' | 'contention'> & { readonly cpu: number; readonly used: number | null }

/** How a computer stands for a while. */
const MOODS: ReadonlyArray<Mood> = [
  { cpu: 0.2, used: 50, pressure: null, contention: 0.5 },
  { cpu: 0.2, used: 50, pressure: 'normal', contention: 0.5 },
  { cpu: 0.2, used: 99, pressure: 'normal', contention: 0.5 },
  { cpu: 0.2, used: null, pressure: null, contention: 0.5 },
  { cpu: 1, used: 50, pressure: null, contention: 1 },
  { cpu: 1, used: 50, pressure: 'normal', contention: 1.25 },
  { cpu: 0.9, used: 50, pressure: null, contention: null },
  { cpu: 0.7, used: 80, pressure: null, contention: null },
  { cpu: 0.2, used: 85, pressure: null, contention: 1 },
  { cpu: 0.2, used: 90, pressure: null, contention: 0.5 },
  { cpu: 1, used: 92, pressure: null, contention: 3 },
  { cpu: 0.2, used: 50, pressure: 'warning', contention: 0.5 },
  { cpu: 0.2, used: 95, pressure: null, contention: 0.5 },
  { cpu: 0.2, used: null, pressure: 'critical', contention: 0.5 },
]

describe('the vectors of how many may work under pressure', () => {
  it.each([2, 3, 5, 8])('are as they are written, where the person says %i', (configured) => {
    const random = randomBy(configured)
    const admission = new PressureAdmission()
    const readings: Array<{ readonly reading: PressureReading; readonly active: number }> = []
    const answers: Array<{ readonly changed: boolean; readonly capacity: number; readonly why: string | null }> = []
    let [at, busy, total, left] = [0, 0, 0, 0]
    let mood = MOODS[0]!
    for (let n = 0; n < 150; n++) {
      if (left-- <= 0) {
        // Well every other while, so places come back too.
        mood = MOODS[random() < 0.5 ? Math.floor(random() * 2) : Math.floor(random() * MOODS.length)]!
        left = 2 + Math.floor(random() * 20)
      }
      const odd = random()
      // Five seconds on, as a rule; the same moment read again, or a sleep.
      if (odd >= 0.005) at += odd < 0.01 ? 30_001 : 5_000
      if (odd >= 0.01 && odd < 0.015) [busy, total] = [0, 0]
      total += 20_000
      busy += 20_000 * mood.cpu
      const reading: PressureReading = {
        at,
        cores: { busy, total, count: odd >= 0.015 && odd < 0.0175 ? 0 : 4 },
        memory: mood.used === null ? null : { used: mood.used, total: odd >= 0.0175 && odd < 0.02 ? 10 : 100 },
        pressure: mood.pressure,
        contention: mood.contention,
      }
      const active = Math.floor(random() * 4)
      readings.push({ reading, active })
      const changed = admission.observe(reading, configured, active)
      answers.push({ changed, capacity: admission.capacity(configured), why: admission.why(configured) })
    }
    kept.vector(`${configured} at once`, { configured, readings }, answers)
  })

  it('are all in the file', () => kept.kept())
})
