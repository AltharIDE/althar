// @vitest-environment node
import type { FeedPosition, FeedPositions } from '@althar/contracts'
import { describe, expect, it } from 'vitest'

import { checkedPositions } from '../../../src/renderer/data/checkedWatch'

const homeId = `home_${'1'.repeat(32)}`
const project = `proj_${'6'.repeat(32)}`
const place = (log: string, sequence = 0, digit = '2'): FeedPosition => ({
  log,
  sequence,
  checkpoint: sequence === 0 ? null : digit.repeat(32),
})
/** The home's places, as a read says them. */
const positions = (...logs: ReadonlyArray<FeedPosition>): FeedPositions => ({ homeId, logs })

describe('the places a remote home is watched from', () => {
  it('refuses another home, unscoped cursors and malformed history markers', () => {
    expect(() => checkedPositions(7, homeId)).toThrow()
    expect(() => checkedPositions([place(homeId)], homeId)).toThrow()
    expect(() => checkedPositions(positions(place(homeId)), `home_${'3'.repeat(32)}`)).toThrow('another home')
    for (const value of [
      { ...place(homeId), checkpoint: '1'.repeat(32) },
      { ...place(homeId, 1), checkpoint: null },
      { ...place(homeId, 1), checkpoint: 'bad' },
      { ...place(homeId), log: 'unscoped' },
    ])
      expect(() => checkedPositions(positions(value), homeId)).toThrow()
    expect(checkedPositions(positions(place(homeId, 3), place(project)), homeId)).toEqual(positions(place(homeId, 3), place(project)))
  })
})
