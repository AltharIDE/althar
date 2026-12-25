import { deepEqual } from 'node:assert/strict'
import { test } from 'node:test'

import { lettersIn, type Traced } from './inside'

const stage = (name: string, ph: 'b' | 'e', ms: number, event_type?: string): Traced => ({
  name,
  ph,
  pid: 7,
  id2: { local: '0x3' },
  ts: ms * 1000,
  args: event_type === undefined ? {} : { event_latency: { event_type } },
})
const key = (at: number, swap: number | undefined) => [
  stage('EventLatency', 'b', at, 'KEY_PRESSED'),
  ...(swap === undefined ? [] : [stage('StartDrawToSwapStart', 'b', swap - 2), stage('StartDrawToSwapStart', 'e', swap)]),
  stage('EventLatency', 'e', (swap ?? at) + 5),
]

test('a letter is timed to the frame it is in, not to the next of what moves already', () => {
  const swaps = [5, 21, 38, 54, 71].map((ms): Traced => ({ name: 'Swap', ph: 'X', ts: ms * 1000, args: {} }))
  // The second has the first's number again; the third was drawn in no frame.
  const heard = [...swaps, ...key(0, 71), ...key(120, 167), ...key(240, undefined)]
  deepEqual(lettersIn(heard, 0), [71, 47])
  deepEqual(lettersIn(heard, 100_000), [47])
})
