import { cleanup, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { ChangeSummary, ThreadSnapshot } from '@althar/contracts'

import { Outputs } from '../../../../src/renderer/features/task/Outputs'
import { change, fakeClient, snapshot } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A sanity pass over what a task's pull request card offers the person: here,
 * commits that wait on the task's branch for Ship (docs/decisions/tasks.md,
 * "What the turn commits waits for Ship"), before Ship and while Ship's review
 * reads them, as PR #820's two did. Each test names a state the runtime gives,
 * and asserts what the decisions say the card offers.
 */

const show = (snap: ThreadSnapshot) =>
  withServices(
    <Outputs
      snapshot={snap}
      pending={false}
      doing={null}
      error={null}
      merging={null}
      mergeRefused={null}
      onAccept={vi.fn()}
      onMergeHere={vi.fn()}
      onOpenChange={vi.fn()}
      onPush={vi.fn()}
      onMarkReady={vi.fn()}
      onMarkAllReady={vi.fn()}
      onOpenFile={vi.fn()}
      onPushBranch={vi.fn()}
      onConnect={vi.fn()}
      onReplace={vi.fn()}
      onBringIn={vi.fn()}
      ship={{
        ship: vi.fn(async () => {}),
        shipChoice: null,
        chooseShipRoute: vi.fn(),
        shipPressed: null,
        routeShip: vi.fn(async () => {}),
        shipRerouted: null,
        skipReview: vi.fn(async () => {}),
      }}
    />,
    fakeClient().client,
  )

/**
 * A task whose draft pull request is open, and two commits the person's turns with its lead made wait for Ship on its
 * branch: as the runtime gives it, `held` on the task, the commits ahead of the pull request, and no `pushing` (the runtime
 * says nothing of a hold for Ship there). `phase` and `step` as where it stands.
 */
const heldForShip = (phase: 'ready' | 'running', step: string | null): ThreadSnapshot => {
  const pr: ChangeSummary = change({
    number: 820,
    url: 'https://github.com/meridian/api/pull/820',
    draft: true,
    checks: {
      outcome: 'passed',
      passed: 1,
      failed: 0,
      running: 0,
      total: 1,
      failing: [],
      list: [{ name: 'verify', state: 'passed', summary: null }],
    },
    head: 'abc123',
    localHead: 'def456',
    unpushed: 2,
  })
  const base = snapshot({ session: null })
  return { ...base, task: { ...base.task, phase, step, changes: [pr], held: { since: '2026-11-12T17:59:54.031Z', commits: 2 } } }
}

describe('commits held for Ship, as the task’s pull request card offers them', () => {
  // Finding (sanity pass): what the person's turns commit waits for Ship, and the runtime refuses the person's Push of it
  // (ShipRefused) until Ship sends it up. Ready, the card offers Ship and no Push. Once the person pressed Ship the task was
  // under way (Ship's review reads the commits), and Outputs dropped the hold (`held = ready ? task.held : undefined`), so the
  // card offered "Push 2 commits" beside the Ship under way, as PR #820's did. Now the hold holds whatever the phase: only
  // Ship's button waits for the task to be ready.
  it('offers no Push for the commits Ship’s review is reading', () => {
    show(heldForShip('ready', null))
    expect(screen.getByRole('button', { name: /^Ship/ })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Push 2 commits' })).toBeNull()
    cleanup()
    // The person pressed Ship: its review reads the two commits, and Ship stays where it was, greyed at its review.
    const reviewing = heldForShip('running', 'review')
    show({ ...reviewing, task: { ...reviewing.task, shipping: { route: { review: true, far: 'ready' }, at: 'review' } } })
    expect(screen.queryByRole('button', { name: 'Push 2 commits' })).toBeNull()
    expect(screen.getByRole('button', { name: /^Reviewing/ }).getAttribute('aria-disabled')).toBe('true')
  })
})
