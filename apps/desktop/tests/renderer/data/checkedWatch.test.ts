// @vitest-environment node
import { ApiError, type FeedPosition, type FeedPositions, type WatchEvent } from '@althar/contracts'
import { Effect, Stream } from 'effect'
import { describe, expect, it, vi } from 'vitest'

import { checkedPositions, checkedWatch, keptPlaces } from '../../../src/renderer/data/checkedWatch'

const homeId = `home_${'1'.repeat(32)}`
const project = `proj_${'6'.repeat(32)}`
const place = (log: string, sequence = 0, digit = '2'): FeedPosition => ({
  homeId,
  log,
  sequence,
  checkpoint: sequence === 0 ? null : digit.repeat(32),
})
const changed = (log: string, sequence: number, cursor = sequence, digit = '2'): WatchEvent => ({
  _tag: 'Changed',
  cursor,
  log,
  sequence,
  checkpoint: digit.repeat(32),
  aggregateType: 'task',
  aggregateId: 'task',
  projectId: log === homeId ? null : log,
  threadId: null,
})
const restored = new ApiError({ reason: 'SnapshotRequired', message: 'Restored history' })
const result = <A, E>(effect: Effect.Effect<A, E>) => Effect.runPromise(Effect.result(effect))

describe('checked home feeds', () => {
  it('refuses another home, unscoped cursors and malformed history markers', () => {
    expect(() => checkedPositions(7, homeId)).toThrow()
    expect(() => checkedPositions([place(homeId)], `home_${'3'.repeat(32)}`)).toThrow('another home')
    for (const value of [
      { ...place(homeId), checkpoint: '1'.repeat(32) },
      { ...place(homeId, 1), checkpoint: null },
      { ...place(homeId, 1), checkpoint: 'bad' },
      { ...place(homeId), log: 'unscoped' },
    ])
      expect(() => checkedPositions([value], homeId)).toThrow()
    expect(checkedPositions([place(homeId, 3), place(project)], homeId)).toEqual([place(homeId, 3), place(project)])
  })

  it('keeps each log’s place as it hears it, passes a change on once, and reads again a log that went on without it', () => {
    const kept = keptPlaces(homeId, [place(homeId, 3), place(project, 5)])
    // A project's own change, on the home's log and then its own: once.
    expect(kept.heard(changed(homeId, 4, 20))).toEqual(changed(homeId, 4, 20))
    expect(kept.heard(changed(project, 6, 20))).toBeUndefined()
    // The same change again is passed over.
    expect(kept.heard(changed(project, 6, 20))).toBeUndefined()
    // A log met past its next place, or behind it, is read again from there; the others go on.
    expect(kept.heard(changed(project, 9, 21))).toEqual({
      _tag: 'SnapshotRequired',
      log: project,
      why: 'moved',
      position: place(project, 9),
    })
    expect(kept.heard(changed(homeId, 2, 22, '3'))).toEqual({
      _tag: 'SnapshotRequired',
      log: homeId,
      why: 'mismatch',
      position: place(homeId, 2, '3'),
    })
    expect(kept.heard(changed(project, 10, 23))).toEqual(changed(project, 10, 23))
    // A log the home says to read again goes on from where it says, or is forgotten where the home has none.
    const other = `proj_${'7'.repeat(32)}`
    kept.heard({ _tag: 'SnapshotRequired', log: other, why: 'unheld', position: place(other, 4) })
    kept.heard({ _tag: 'SnapshotRequired', log: project, why: 'elsewhere', position: null })
    expect(kept.positions()).toEqual([place(homeId, 2, '3'), place(other, 4)])
    // A place of another home is never kept.
    expect(() =>
      kept.heard({
        _tag: 'SnapshotRequired',
        log: other,
        why: 'unheld',
        position: { ...place(other, 4), homeId: `home_${'3'.repeat(32)}` },
      }),
    ).toThrow('another home')
  })

  it('uses a fresh home-scoped snapshot after the home refuses the watch whole, and does not loop on an invalid feed', async () => {
    const watched: FeedPositions[] = []
    const reset = vi.fn()
    const snapshot = vi.fn(() => Effect.succeed({ cursor: 8, positions: [place(homeId, 8, '4')], projects: [] }))
    const watch = (from: FeedPositions) => {
      watched.push(from)
      return Stream.fail(restored)
    }
    const ended = await result(checkedWatch({ watch, snapshot }, homeId, [place(homeId, 3)], () => {}, undefined, reset))
    expect(ended).toMatchObject({ _tag: 'Failure', failure: { reason: 'SnapshotRequired' } })
    expect(watched).toEqual([[place(homeId, 3)], [place(homeId, 8, '4')]])
    expect(snapshot).toHaveBeenCalledTimes(1)
    expect(reset).toHaveBeenCalledTimes(1)
  })

  it('reads again only a log whose place moved, goes on with the others, and never retries a closed tunnel', async () => {
    const heard: WatchEvent[] = []
    const snapshot = vi.fn(() => Effect.succeed({ cursor: 10, positions: [place(homeId, 10)], projects: [] }))
    const watched: FeedPositions[] = []
    const watch = (from: FeedPositions) => {
      watched.push(from)
      return watched.length === 1
        ? Stream.make(changed(homeId, 3), changed(project, 9), changed(homeId, 4), changed(project, 10))
        : Stream.empty
    }
    const ended = await result(
      checkedWatch({ watch, snapshot }, homeId, [place(homeId, 2), place(project, 1)], (event) => heard.push(event)),
    )
    expect(heard).toEqual([
      changed(homeId, 3),
      { _tag: 'SnapshotRequired', log: project, why: 'moved', position: place(project, 9) },
      changed(homeId, 4),
      changed(project, 10),
    ])
    expect(snapshot).not.toHaveBeenCalled()
    expect(ended).toMatchObject({ _tag: 'Failure', failure: { reason: 'ConnectionClosed' } })
    expect(watched).toHaveLength(1)
  })

  it('fails closed if a fresh snapshot is missing its checked positions or belongs to another home', async () => {
    for (const next of [undefined, [{ ...place(homeId, 5), homeId: `home_${'5'.repeat(32)}` }]]) {
      const reset = vi.fn()
      const ended = await result(
        checkedWatch(
          { watch: () => Stream.fail(restored), snapshot: () => Effect.succeed({ cursor: 5, positions: next, projects: [] }) },
          homeId,
          [place(homeId)],
          () => {},
          undefined,
          reset,
        ),
      )
      expect(ended._tag).toBe('Failure')
      expect(reset).not.toHaveBeenCalled()
    }
  })
})
