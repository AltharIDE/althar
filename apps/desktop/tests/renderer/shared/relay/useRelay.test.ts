import type { RelayReach } from '@althar/contracts'
import { describe, expect, it } from 'vitest'

import { missedWhen, stageOf } from '../../../../src/renderer/shared/relay/useRelay'

/* How the window reads the workspace's relay: its state as the relay's parts show it, and when a phone missed the workspace. */

const reach = (given: Partial<RelayReach>): RelayReach => ({ switchable: true, on: true, state: 'off', ...given })

describe('the relay, as the window shows it', () => {
  it('reads each state as a stage, signed out by why it stopped', () => {
    expect(stageOf(reach({ state: 'on' }))).toEqual({ kind: 'on' })
    expect(stageOf(reach({ state: 'connecting' }))).toEqual({ kind: 'connecting' })
    expect(stageOf(reach({ state: 'connecting', problem: 'Unreached.' }))).toEqual({ kind: 'connecting', problem: 'Unreached.' })
    expect(stageOf(reach({ state: 'signed_out' }))).toEqual({ kind: 'out' })
    expect(stageOf(reach({ state: 'signed_out', why: 'lapsed' }))).toEqual({ kind: 'lapsed' })
    expect(stageOf(reach({ state: 'signed_out', why: 'removed' }))).toEqual({ kind: 'removed' })
    expect(stageOf(reach({ state: 'copied' }))).toEqual({ kind: 'copied' })
    expect(stageOf(reach({ state: 'stopped', problem: 'Refused.' }))).toEqual({ kind: 'stopped', problem: 'Refused.' })
    expect(stageOf(reach({ on: false, state: 'off' }))).toEqual({ kind: 'off' })
    // A state a newer workspace sends that this window doesn't know: off, with its switch.
    expect(stageOf(reach({ state: 'unknown' }))).toEqual({ kind: 'off' })
  })

  it('says when a phone missed the workspace as a person would', () => {
    const now = new Date(2025, 0, 9, 15, 40)
    expect(missedWhen(new Date(2025, 0, 9, 8, 12).getTime(), now)).toMatch(/^today at 8:12/)
    expect(missedWhen(new Date(2025, 0, 5, 8, 12).getTime(), now)).toMatch(/^on 5 Jan at 8:12|^on Jan 5 at 8:12/)
  })
})
