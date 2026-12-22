import { join } from 'node:path'

import { fileHolds } from '@althar/provider-adapters/testing'

/** The markers the first-word specs hold the fake agent at, each until its file is written (firstWord.spec.ts). */
const MARKERS = [
  '[answers-after:6s]',
  '[thinks-after:4s]',
  '[reads-after:4s]',
  '[fails-after:4s]',
  '[answers-after:5s]',
  '[answers-after:1s]',
  '[answers-after:20s]',
  '[ends-after:3s]',
  '[answers-after:45s]',
  '[answers-after:36s]',
]

/** The fake agent's holds, their files under `home`, and the environment that has the app's agent wait at them. */
export const heldAgent = (home: string) => {
  const files = Object.fromEntries(MARKERS.map((marker, index) => [marker, join(home, `agent-${index}`)]))
  return { gates: fileHolds(files), env: { ALTHAR_FAKE_AGENT_HELD: JSON.stringify(files) } }
}
