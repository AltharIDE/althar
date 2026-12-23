import { expect, test } from 'bun:test'

import { replayFor } from './plays'

test('a play that threw on the motion clock is played again from its script', () => {
  const own = [{ do: 'click' }]
  expect(replayFor(undefined, 'Received element is not visible', () => own)).toBe(own)
  expect(replayFor(undefined, null, () => own)).toBeUndefined()
  expect(replayFor(own, 'Received element is not visible', () => own)).toBeUndefined()
  expect(replayFor(undefined, 'it threw', () => undefined)).toBeUndefined()
})
