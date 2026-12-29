// @vitest-environment node
import type { FeedPosition, FeedPositions } from '@althar/contracts'
import { describe, expect, it } from 'vitest'

import { checkedPositions } from '../../../src/renderer/data/checkedWatch'

const workspaceId = `home_${'1'.repeat(32)}`
const project = `proj_${'6'.repeat(32)}`
const place = (log: string, sequence = 0, digit = '2'): FeedPosition => ({
  log,
  sequence,
  checkpoint: sequence === 0 ? null : digit.repeat(32),
})
/** The workspace's places, as a read says them. */
const positions = (...logs: ReadonlyArray<FeedPosition>): FeedPositions => ({ workspaceId, logs })

describe('the places a remote workspace is watched from', () => {
  it('refuses another workspace, unscoped cursors and malformed history markers', () => {
    expect(() => checkedPositions(7, workspaceId)).toThrow()
    expect(() => checkedPositions([place(workspaceId)], workspaceId)).toThrow()
    expect(() => checkedPositions(positions(place(workspaceId)), `home_${'3'.repeat(32)}`)).toThrow('another workspace')
    for (const value of [
      { ...place(workspaceId), checkpoint: '1'.repeat(32) },
      { ...place(workspaceId, 1), checkpoint: null },
      { ...place(workspaceId, 1), checkpoint: 'bad' },
      { ...place(workspaceId), log: 'unscoped' },
    ])
      expect(() => checkedPositions(positions(value), workspaceId)).toThrow()
    expect(checkedPositions(positions(place(workspaceId, 3), place(project)), workspaceId)).toEqual(
      positions(place(workspaceId, 3), place(project)),
    )
  })
})
