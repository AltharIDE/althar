import { deepEqual } from 'node:assert/strict'
import { test } from 'node:test'

import { beatAfter, lettersIn, showedIn, type Traced } from './inside'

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

test('a frame of the page is seen as it is presented, drawn at its own time, with what was scrolled before it was submitted', () => {
  const of = (local: string, name: string, ph: 'b' | 'e', ms: number, pid = 7): Traced => ({
    name,
    ph,
    pid,
    id2: { local },
    ts: ms * 1000,
    args: {},
  })
  const frame = (local: string, from: number, submitted: number | undefined, to: number, pid?: number) => [
    of(local, 'PipelineReporter', 'b', from, pid),
    ...(submitted === undefined ? [] : [of(local, 'SubmitCompositorFrameToPresentationCompositorFrame', 'b', submitted, pid)]),
    of(local, 'PipelineReporter', 'e', to, pid),
  ]
  const scrolled = (ms: number, provided_to_compositor_delta_y: number): Traced => ({
    name: 'InputHandlerProxy::HandleGestureScrollUpdate_Result',
    ph: 'X',
    pid: 7,
    ts: ms * 1000,
    args: { scroll_deltas: { provided_to_compositor_delta_y } },
  })
  const heard = [
    { name: 'felt', ph: 'I', pid: 7, ts: 100_000, args: {} },
    scrolled(90, 500),
    scrolled(112, 10),
    scrolled(118, 20),
    ...frame('0x1', 105, 115, 133),
    // The page's own part of the first, begun a frame before; another process's; and one that was never submitted.
    ...frame('0x3', 88, 114, 133),
    ...frame('0x1', 105, 115, 134, 8),
    ...frame('0x2', 121, undefined, 140),
    ...frame('0x2', 141, 144, 167),
  ]
  deepEqual(showedIn(heard, 100_000, 16), [
    { at: 33, timed: 5, scrolled: 10, every: 16 },
    { at: 67, timed: 41, scrolled: 30, every: 16 },
  ])
})

test('a frame handed over late is seen at a later beat', () => {
  deepEqual([beatAfter(9, 10, 8), beatAfter(10.5, 10, 8), beatAfter(27, 10, 8)], [10, 18, 34])
})
