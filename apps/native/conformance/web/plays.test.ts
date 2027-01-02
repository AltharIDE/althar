import { equal } from 'node:assert/strict'
import { test } from 'node:test'

import { replayFor } from './plays'

test('a play that threw on the motion clock is played again from its script', () => {
  const own = [{ do: 'click' }]
  equal(
    replayFor(undefined, 'Received element is not visible', () => own),
    own,
  )
  equal(
    replayFor(undefined, null, () => own),
    undefined,
  )
  equal(
    replayFor(own, 'Received element is not visible', () => own),
    undefined,
  )
  equal(
    replayFor(undefined, 'it threw', () => undefined),
    undefined,
  )
})
