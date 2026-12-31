import { cleanup, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { type ChangedFile, type ChangeSummary, THREAD_LINK_FEATURE, type ThreadSnapshot } from '@althar/contracts'

import { Outputs } from '../../../../src/renderer/features/task/Outputs'
import { mergeWaitOf } from '../../../../src/renderer/features/task/outputs/mergeWait'
import type { ShipModel } from '../../../../src/renderer/features/task/outputs/ShipControl'
import { change, fakeClient, items, snapshot } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A task's outputs on their own: what it changed, card by card, as a task of
 * several repositories, one reviewed, one merged here and one that went back
 * to work after its pull requests show them.
 */

const FILE: ChangedFile = { path: 'src/checkout.ts', from: null, status: 'modified', add: 4, del: 1, binary: false, uncommitted: false }

const task = (overrides: Partial<ThreadSnapshot['task']>, rest: Partial<ThreadSnapshot> = {}) =>
  snapshot({ session: null, ...rest, task: { ...snapshot().task, phase: 'ready', ...overrides } })

/** A pull request in a repository of the task's, open and ready unless told otherwise, with its checks passed. */
const pr = (repository: string, number: number, overrides: Partial<ChangeSummary> = {}): ChangeSummary =>
  change({
    repository: `kestrel/${repository}`,
    slug: repository,
    number,
    url: `https://github.com/kestrel/${repository}/pull/${number}`,
    draft: false,
    checks: {
      outcome: 'passed',
      passed: 1,
      failed: 0,
      running: 0,
      total: 1,
      failing: [],
      list: [{ name: 'test', state: 'passed', summary: null }],
    },
    ...overrides,
  })

const show = (
  snap: ThreadSnapshot,
  props: {
    error?: string | null
    mergeBlocked?: { readonly repository: string | null; readonly checkedOut: string | null } | null
    onOpenCheckout?: (blocked: { readonly repository: string | null; readonly checkedOut: string | null }) => void
    merging?: string | null
    mergeRefused?: string | null
    doing?: string | null
    pending?: boolean
    ship?: Partial<ShipModel>
    whenGreen?: React.ComponentProps<typeof Outputs>['whenGreen']
  } = {},
) => {
  const handlers = {
    onAccept: vi.fn(),
    onMergeHere: vi.fn(),
    onOpenChange: vi.fn(),
    onPush: vi.fn(),
    onMarkReady: vi.fn(),
    onMarkAllReady: vi.fn(),
    onOpenFile: vi.fn(),
    onPushBranch: vi.fn(),
    onConnect: vi.fn(),
    onBringIn: vi.fn(),
  }
  const ship = {
    ship: vi.fn(async () => {}),
    shipChoice: null,
    chooseShipRoute: vi.fn(),
    shipPressed: null,
    routeShip: vi.fn(async () => {}),
    shipRerouted: null,
    skipReview: vi.fn(async () => true),
    ...props.ship,
  }
  withServices(
    <Outputs
      snapshot={snap}
      ship={ship}
      pending={props.pending ?? false}
      doing={props.doing ?? null}
      error={props.error ?? null}
      merging={props.merging ?? null}
      mergeRefused={props.mergeRefused ?? null}
      {...(props.whenGreen === undefined ? {} : { whenGreen: props.whenGreen })}
      {...(props.mergeBlocked === undefined ? {} : { mergeBlocked: props.mergeBlocked })}
      {...(props.onOpenCheckout === undefined ? {} : { onOpenCheckout: props.onOpenCheckout })}
      {...handlers}
    />,
    fakeClient().client,
  )
  return { ...handlers, onShip: ship.ship, ship }
}

describe('what a task changed, card by card', () => {
  it('keeps the queue default and sends bypass only from the secondary action at the viewed head', async () => {
    const one = pr('api', 12, { canBypassQueue: true })
    const { onAccept } = show(task({ changes: [one] }))
    await userEvent.click(screen.getByRole('button', { name: 'Accept and merge' }))
    expect(onAccept).toHaveBeenLastCalledWith([{ head: one.head, url: one.url }])
    await userEvent.click(screen.getByRole('button', { name: 'Other ways to merge' }))
    await userEvent.click(screen.getByRole('menuitem', { name: 'Merge without queue' }))
    expect(onAccept).toHaveBeenLastCalledWith([{ head: one.head, url: one.url, bypassQueue: true }])
  })

  it.each([false, undefined])('has no override when bypass permission is %s', (canBypassQueue) => {
    show(task({ changes: [pr('api', 12, canBypassQueue === undefined ? {} : { canBypassQueue })] }))
    expect(screen.queryByRole('button', { name: 'Other ways to merge' })).toBeNull()
  })

  it('keeps a queued PR in place and offers an authorized bypass instead of another normal merge', async () => {
    const one = pr('api', 12, { queued: true, canBypassQueue: true })
    const { onAccept } = show(task({ changes: [one], phase: 'running' }))
    expect(screen.getByText('In the merge queue')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Accept and merge' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Other ways to merge' }))
    await userEvent.click(screen.getByRole('menuitem', { name: 'Merge without queue' }))
    expect(onAccept).toHaveBeenCalledWith([{ head: one.head, url: one.url, bypassQueue: true }])
  })

  it('bypasses only the named next repository in a stack, preserving the default for the rest', async () => {
    const first = pr('api', 12, { canBypassQueue: true })
    const second = pr('web', 18, { canBypassQueue: true })
    const { onAccept } = show(task({ changes: [first, second] }))
    await userEvent.click(screen.getByRole('button', { name: 'Each on its own' }))
    await userEvent.click(screen.getByRole('menuitem', { name: 'Merge api without queue' }))
    expect(onAccept).toHaveBeenCalledWith([{ head: first.head, url: first.url, bypassQueue: true }])
  })

  it.each(['draft', 'working', 'merged', 'closed'] as const)('has no bypass action for work that is %s', (state) => {
    const one = pr('api', 12, {
      canBypassQueue: true,
      draft: state === 'draft',
      ...(state === 'merged' || state === 'closed' ? { state } : {}),
    })
    show(task({ changes: [one], phase: state === 'working' ? 'running' : state === 'merged' || state === 'closed' ? 'settled' : 'ready' }))
    expect(screen.queryByRole('button', { name: 'Other ways to merge' })).toBeNull()
  })

  it('keeps queue bypass unavailable while commits wait for Ship', async () => {
    const one = pr('api', 12, { canBypassQueue: true })
    show(task({ changes: [one], held: { commits: 2, since: '2026-10-01T10:00:00Z' } }))
    const more = screen.queryByRole('button', { name: 'Other ways to merge' })
    if (more !== null) await userEvent.click(more)
    expect(screen.queryByRole('menuitem', { name: 'Merge without queue' })).toBeNull()
  })

  it.each([false, true])('keeps a sibling’s published PR available while another repository needs Ship (queued: %s)', async (queued) => {
    const published = pr('web', 18, { canBypassQueue: true, queued })
    const { onAccept } = show(
      task({
        end: 'draft',
        changes: [pr('api', 12, { state: 'merged' }), published],
        unshipped: { commits: 1, add: 4, del: 0 },
      }),
    )
    expect(screen.getByRole('button', { name: /^Ship/ })).toBeTruthy()
    if (!queued) {
      await userEvent.click(screen.getByRole('button', { name: 'Accept and merge web' }))
      expect(onAccept).toHaveBeenLastCalledWith([{ head: published.head, url: published.url }])
    }
    await userEvent.click(screen.getByRole('button', { name: 'Other ways to merge' }))
    await userEvent.click(screen.getByRole('menuitem', { name: queued ? 'Merge web without queue' : 'Merge without queue' }))
    expect(onAccept).toHaveBeenLastCalledWith([{ head: published.head, url: published.url, bypassQueue: true }])
  })

  it('makes merging here the quieter choice under Ship, and the main one without it', () => {
    const here = [{ repository: 'kestrel', name: 'kestrel', branch: 'main', head: 'abc111' }]
    const made = { end: 'none' as const, commits: 3, files: [FILE], here }
    show(task({ ...made, held: { since: '2026-11-28T10:00:00.000Z', commits: 3 } }))
    expect(screen.getByRole('button', { name: /^Ship/ }).className).toContain('signal')
    expect(screen.getByRole('button', { name: /^Merge into main/ }).className).not.toContain('signal')
    cleanup()
    show(task(made, { host: null }))
    expect(screen.queryByRole('button', { name: /^Ship|pull request/ })).toBeNull()
    expect(screen.getByRole('button', { name: /^Merge into main/ }).className).toContain('signal')
  })

  it.each(['draft', 'ready'] as const)('offers Ship for committed work ending in a %s pull request before any hold exists', async (end) => {
    const here = [
      {
        repository: 'kestrel',
        name: 'kestrel',
        branch: 'main',
        head: 'abc111',
        remote: { name: 'origin', branch: 'althar/add-a-retry', pushed: false, ahead: 9, newPullRequest: null },
      },
    ]
    const { onShip, onOpenChange, onPushBranch, onMergeHere } = show(
      task({ end, commits: 9, files: [FILE], here, steps: [{ key: 'review', agentId: 'codex', model: null, skipped: false }] }),
    )
    await userEvent.click(screen.getByRole('button', { name: /^Ship/ }))
    expect(onShip).toHaveBeenCalledOnce()
    expect(screen.queryByRole('button', { name: /Open a .*pull request/ })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Push to origin' })).toBeNull()
    expect(screen.queryByRole('button', { name: /Merge into/ })).toBeNull()
    expect(onOpenChange).not.toHaveBeenCalled()
    expect(onPushBranch).not.toHaveBeenCalled()
    expect(onMergeHere).not.toHaveBeenCalled()
  })

  it('ships committed work on an explicitly stopped task without offering a raw publication bypass', async () => {
    const stopped = task({ end: 'draft', phase: 'stopped', stopped: { by: 'interrupted', at: null }, commits: 2, files: [FILE] })
    const { onShip } = show(stopped)
    await userEvent.click(screen.getByRole('button', { name: /^Ship/ }))
    expect(onShip).toHaveBeenCalledOnce()
    expect(screen.queryByRole('button', { name: 'Open a draft pull request' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Push to origin' })).toBeNull()
    cleanup()
    show({ ...stopped, session: { ...snapshot().session!, turnRunning: true } })
    expect(screen.queryByRole('button', { name: /^Ship/ })).toBeNull()
  })

  it('ships a next pull request through its ending, and offers no Ship when no committed work remains', async () => {
    const changes = [pr('api', 1, { state: 'merged' })]
    const { onShip } = show(task({ end: 'draft', changes, commits: 12, unshipped: { commits: 2, add: 5, del: 0 } }))
    await userEvent.click(screen.getByRole('button', { name: /^Ship/ }))
    expect(onShip).toHaveBeenCalledOnce()
    expect(screen.queryByRole('button', { name: 'Open a new draft pull request' })).toBeNull()
    cleanup()
    show(task({ end: 'draft', changes, commits: 12, unshipped: null }))
    expect(screen.queryByRole('button', { name: /^Ship/ })).toBeNull()
    cleanup()
    show(task({ end: 'draft', commits: 0, files: [{ ...FILE, uncommitted: true }] }))
    expect(screen.queryByRole('button', { name: /^Ship/ })).toBeNull()
  })

  it('ships a new repository’s pull request even while a sibling pull request is open', async () => {
    const { onShip } = show(task({ end: 'draft', changes: [pr('api', 1)], unshipped: { commits: 2, add: 5, del: 0 } }))
    await userEvent.click(screen.getByRole('button', { name: /^Ship/ }))
    expect(onShip).toHaveBeenCalledOnce()
    expect(screen.queryByRole('button', { name: 'Open a new draft pull request' })).toBeNull()
  })

  it.each([
    ['merged', false],
    ['merged', true],
    ['open', false],
    ['open', true],
  ] as const)('offers reconnecting before shipping beside a %s pull request (held: %s)', async (state, held) => {
    const { onConnect, onShip, onOpenChange } = show(
      task(
        {
          end: 'draft',
          changes: [pr('api', 1, { state })],
          unshipped: { commits: 2, add: 5, del: 0 },
          here: [{ repository: 'kestrel/web', name: 'web', branch: 'main', head: 'abc111' }],
          ...(held ? { held: { since: '2026-11-10T09:00:00.000Z', commits: 2 } } : {}),
        },
        { host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: false } },
      ),
    )
    await userEvent.click(screen.getByRole('button', { name: 'Connect GitHub' }))
    expect(onConnect).toHaveBeenCalledOnce()
    expect(screen.queryByRole('button', { name: /^Ship|Open a .*pull request/ })).toBeNull()
    expect(onShip).not.toHaveBeenCalled()
    expect(onOpenChange).not.toHaveBeenCalled()
  })

  it('keeps first-pull-request commits behind Ship while work runs, and offers connecting an unconnected host', () => {
    const here = [{ repository: 'kestrel', name: 'kestrel', branch: 'main', head: 'abc111' }]
    show(task({ end: 'draft', phase: 'running', commits: 9, files: [FILE], here }))
    expect(screen.queryByRole('button', { name: /^Ship/ })).toBeNull()
    expect(screen.queryByRole('button', { name: /Open a .*pull request|Merge into|Push to/ })).toBeNull()
    cleanup()
    show(task({ end: 'draft', commits: 9, files: [FILE], here }, { session: { ...snapshot().session!, turnRunning: true } }))
    expect(screen.queryByRole('button', { name: /^Ship/ })).toBeNull()
    expect(screen.queryByRole('button', { name: /Open a .*pull request|Merge into|Push to/ })).toBeNull()
    cleanup()
    show(
      task(
        { end: 'draft', commits: 9, files: [FILE], here },
        { host: { product: 'github', name: 'GitHub', webUrl: 'https://github.com', connected: false } },
      ),
    )
    expect(screen.getByRole('button', { name: 'Connect GitHub' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Ship|Merge into|Push to/ })).toBeNull()
  })

  it('names Ship’s route, and goes as far as merged from its chevron, with no Merge or Push beside it', async () => {
    const changes = [pr('api', 1, { localHead: 'def456', unpushed: 2 })]
    const { onShip, ship } = show(
      task({
        changes,
        held: { since: '2026-11-10T09:00:00.000Z', commits: 2 },
        shipRoute: { route: { review: true, far: 'ready' }, reviewable: true, bent: null },
      }),
    )
    expect(screen.getByRole('button', { name: 'Ship review, then push, then ready' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Review and merge|Merge now|Push 2 commits|Accept and merge/ })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'How far it goes' }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: /Merged/ }))
    expect(ship.chooseShipRoute).toHaveBeenLastCalledWith({ review: true, far: 'merge' })
    await userEvent.click(screen.getByRole('button', { name: /^Ship/ }))
    expect(onShip).toHaveBeenCalledOnce()
  })

  it('keeps Ship in place, greyed at its stop, while it runs: nothing to press beside it, its review skippable', async () => {
    const changes = [pr('api', 1, { draft: true, localHead: 'def456', unpushed: 2 })]
    const { onShip, onPush, onMarkReady, ship } = show(
      task({
        phase: 'running',
        changes,
        held: { since: '2026-11-10T09:00:00.000Z', commits: 2 },
        shipping: { route: { review: true, far: 'merge' }, at: 'review' },
        skipReview: true,
      }),
    )
    const going = screen.getByRole('button', { name: /^Reviewing/ })
    expect(going.getAttribute('aria-disabled')).toBe('true')
    await userEvent.click(going)
    expect(onShip).not.toHaveBeenCalled()
    expect(screen.queryByRole('button', { name: /Push 2 commits|Mark ready for review/ })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'How far it goes' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: /Skip the review/ }))
    expect(ship.skipReview).toHaveBeenCalledOnce()
    expect(onPush).not.toHaveBeenCalled()
    expect(onMarkReady).not.toHaveBeenCalled()
  })

  it('shows Ship under way from the press, before the runtime says so', () => {
    const changes = [pr('api', 1, { localHead: 'def456', unpushed: 2 })]
    show(task({ changes, held: { since: '2026-11-10T09:00:00.000Z', commits: 2 } }), {
      ship: { shipPressed: { route: { review: false, far: 'push' }, at: 'push' } },
    })
    expect(screen.getByRole('button', { name: /^Pushing 2 commits/ })).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Ship/ })).toBeNull()
  })

  it('accepts every pull request still open in a task of several, at the head each showed, and not one merged already', async () => {
    const changes = [
      pr('api', 1),
      pr('web', 2, { head: null }),
      // Its checks not heard of yet: the others' still show.
      pr('docs', 3, { checks: null }),
      pr('infra', 4, { state: 'merged' }),
    ]
    const { onAccept } = show(task({ changes }))
    // Each its own checks; infra's merged, the rest named.
    expect(screen.getByRole('button', { name: 'api’s checks: 1 check passed' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'web’s checks: 1 check passed' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^docs’s checks/ })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Accept and merge api, web and docs' }))
    expect(onAccept).toHaveBeenCalledWith([
      { head: 'abc123', url: 'https://github.com/kestrel/api/pull/1' },
      // One whose head Althar never saw goes as none, for the host to refuse.
      { head: '', url: 'https://github.com/kestrel/web/pull/2' },
      { head: 'abc123', url: 'https://github.com/kestrel/docs/pull/3' },
    ])
  })

  it('shows several repositories as one track, in the order they merge, each with where it stands', () => {
    const failing = {
      outcome: 'failed' as const,
      passed: 1,
      failed: 1,
      running: 0,
      total: 2,
      failing: ['e2e:chat'],
      list: [
        { name: 'lint', state: 'passed' as const, summary: null },
        { name: 'e2e:chat', state: 'failed' as const, summary: null },
      ],
    }
    const changes = [
      pr('engine', 52, {
        product: 'gitlab',
        prefix: '!',
        url: 'https://gitlab.com/fnt/engine/-/merge_requests/52',
        repository: 'fnt/engine',
      }),
      pr('frontend', 27, {
        product: 'gitlab',
        prefix: '!',
        url: 'https://gitlab.com/fnt/frontend/-/merge_requests/27',
        repository: 'fnt/frontend',
        draft: true,
        checks: failing,
      }),
      pr('sdk', 14, { conflicts: true, target: 'develop' }),
    ]
    const files = [
      { ...FILE, path: 'engine/schema.graphql' },
      { ...FILE, path: 'frontend/app/chat/page.tsx' },
    ]
    show(task({ changes, files }))
    const [engine, frontend, sdk] = within(screen.getByRole('list', { name: 'In the order they merge' })).getAllByRole('listitem')
    // Each by its own host's words, a link to it.
    expect(within(engine as HTMLElement).getByRole('link', { name: 'Open engine !52 on GitLab' })).toBeTruthy()
    expect(within(sdk as HTMLElement).getByRole('link', { name: 'Open sdk #14 on GitHub' })).toBeTruthy()
    expect(engine?.textContent).not.toMatch(/Draft/)
    expect(frontend?.textContent).toMatch(/Draft/)
    expect(frontend?.textContent).toMatch(/e2e:chat failed/)
    expect(sdk?.textContent).toMatch(/Conflicts with develop/)
    // Its files under each repository, by their paths in it.
    expect(within(screen.getByRole('region', { name: 'frontend' })).getByText('page.tsx')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Mark frontend ready for review' })).toBeTruthy()
  })

  it('marks every draft ready at one press, or one of them from its menu', async () => {
    const changes = [pr('api', 1, { draft: true }), pr('web', 2, { draft: true }), pr('docs', 3)]
    const { onMarkAllReady, onMarkReady } = show(task({ phase: 'waiting', changes }))
    await userEvent.click(screen.getByRole('button', { name: 'Mark 2 drafts ready for review' }))
    expect(onMarkAllReady).toHaveBeenCalledWith(['https://github.com/kestrel/api/pull/1', 'https://github.com/kestrel/web/pull/2'])
    await userEvent.click(screen.getByRole('button', { name: 'Each on its own' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Mark web ready for review' }))
    expect(onMarkReady).toHaveBeenCalledWith('https://github.com/kestrel/web/pull/2')
  })

  it('says both where every one left is a draft, and holds the others while it works', () => {
    const changes = [pr('api', 1, { draft: true }), pr('web', 2, { draft: true })]
    show(task({ phase: 'waiting', changes }), { pending: true, doing: 'ready-all' })
    expect(screen.getByRole('button', { name: 'Mark both ready for review' }).getAttribute('aria-busy')).toBe('true')
    expect((screen.getByRole('button', { name: 'Each on its own' }) as HTMLButtonElement).disabled).toBe(true)
  })

  it('merges the first alone from its menu, the one the others build on', async () => {
    const { onAccept } = show(task({ changes: [pr('engine', 52), pr('frontend', 27)] }))
    await userEvent.click(screen.getByRole('button', { name: 'Each on its own' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Merge engine only' }))
    expect(onAccept).toHaveBeenCalledWith([{ head: 'abc123', url: 'https://github.com/kestrel/engine/pull/52' }])
  })

  it('shows which merges now and which waits, and why the host refused one, on its own repository', () => {
    const changes = [pr('engine', 52), pr('frontend', 27)]
    show(task({ changes }), { pending: true, doing: 'accept', merging: 'https://github.com/kestrel/engine/pull/52' })
    let [engine, frontend] = within(screen.getByRole('list', { name: 'In the order they merge' })).getAllByRole('listitem')
    expect(engine?.textContent).toMatch(/Merging into main/)
    expect(frontend?.textContent).toMatch(/Merges after engine/)
    cleanup()

    const merged = [pr('engine', 52, { state: 'merged' }), pr('frontend', 27)]
    show(task({ changes: merged }), {
      error: 'GitLab refused: main moved on.',
      mergeRefused: 'https://github.com/kestrel/frontend/pull/27',
    })
    ;[engine, frontend] = within(screen.getByRole('list', { name: 'In the order they merge' })).getAllByRole('listitem')
    expect(engine?.textContent).toMatch(/Merged into main/)
    expect(frontend?.textContent).toMatch(/Not merged: GitLab refused: main moved on\./)
    expect(screen.queryByRole('alert')).toBeNull()
    // What's left, by name.
    expect(screen.getByRole('button', { name: 'Accept and merge frontend' })).toBeTruthy()
  })

  it('says one in its merge queue is there, and offers no merge while it is', () => {
    show(task({ changes: [pr('engine', 52, { queued: true }), pr('frontend', 27)] }))
    expect(screen.getByText('In the merge queue')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Accept and merge/ })).toBeNull()
  })

  it('lists what its host needs before it merges in place of its checks’ line, the missing first, with what to do (DEV-204)', () => {
    show(
      task({
        changes: [
          pr('api', 1, {
            target: 'main',
            needs: [
              { kind: 'checks', state: 'met', have: 1, need: 1, required: ['test'] },
              { kind: 'approvals', state: 'unmet', have: 0, need: 1 },
              { kind: 'up_to_date', state: 'unmet', have: 2 },
              { kind: 'conflicts', state: 'met' },
            ],
          }),
        ],
      }),
    )
    const list = screen.getByRole('list', { name: 'What merging needs' })
    expect(within(list).getByText('Needs an approval')).toBeTruthy()
    expect(within(list).getByText('Ask for a review')).toBeTruthy()
    expect(within(list).getByText('2 commits behind main')).toBeTruthy()
    expect(within(list).getByRole('button', { name: /The required check passed/ })).toBeTruthy()
  })

  it('says how its checks went after they passed, on its own card and on each repository’s stop (DEV-200)', () => {
    show(task({ changes: [pr('api', 1, { checksWent: { pushes: 3, fixes: 2 } })] }))
    expect(screen.getByRole('button', { name: 'Its checks: 1 check passed, after 2 fixes' })).toBeTruthy()
    cleanup()
    show(task({ changes: [pr('api', 1, { checksWent: { pushes: 1, fixes: 0 } }), pr('web', 2)] }))
    expect(screen.getByRole('button', { name: 'api’s checks: 1 check passed, on the first push' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'web’s checks: 1 check passed' })).toBeTruthy()
  })

  it('offers Accept and merge on a stopped task whose pull request is ready as it is, and not on one stopped without', async () => {
    const stopped = { phase: 'stopped' as const, stopped: { by: 'althar' as const, at: null } }
    const { onAccept } = show(task({ ...stopped, mergeable: true, changes: [pr('api', 1)] }))
    await userEvent.click(screen.getByRole('button', { name: 'Accept and merge' }))
    expect(onAccept).toHaveBeenCalledWith([{ head: 'abc123', url: 'https://github.com/kestrel/api/pull/1' }])
    cleanup()
    show(task({ ...stopped, changes: [pr('api', 1, { conflicts: true })] }))
    expect(screen.queryByRole('button', { name: 'Accept and merge' })).toBeNull()
  })

  it('says who asked for changes on its last review, on the model its plan gave them', async () => {
    const reviewed = task(
      {
        changes: [pr('api', 1)],
        steps: [
          { key: 'implement', agentId: 'claude-code', model: null, skipped: false },
          { key: 'review', agentId: 'codex', model: 'gpt-5.2', skipped: false },
        ],
      },
      {
        items: [
          items.step({ step: 'review', verdict: 'pass', agentId: 'claude-code' }),
          items.step({ step: 'review', verdict: 'changes_requested', agentId: 'codex' }),
        ],
      },
    )
    show(reviewed)
    expect(await screen.findByText(/Changes asked by/)).toBeTruthy()
    // The plan's model, named as people read it until the agent lists it ("GPT 5.2"), then as the agent does ("gpt-5.2").
    expect(screen.getByText('Changes asked by').closest('p')?.textContent).toMatch(/gpt[-\s]5\.2/i)
  })

  it('shows its review on its branch where it has no pull request yet', async () => {
    const here = [{ repository: 'kestrel', name: 'kestrel', branch: 'main', head: 'abc111' }]
    show(task({ files: [FILE], commits: 1, here }, { items: [items.step({ step: 'review', verdict: 'pass', agentId: 'codex' })] }))
    expect(await screen.findByText(/Reviewed by/)).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Merge into main on this Mac' })).toBeTruthy()
  })

  it('says a merge here with no remote is merged here, and no more, with its review and what went wrong', async () => {
    const merged = [{ repository: 'kestrel', name: 'kestrel', branch: 'main', remote: null, ahead: 0 }]
    show(
      task(
        { phase: 'settled', files: [FILE], commits: 1, merged },
        { items: [items.step({ step: 'review', verdict: 'pass', agentId: 'codex' })] },
      ),
      { error: 'The worktree is gone.' },
    )
    // Only on this computer, as its project is: nothing it lacks is said.
    expect(await screen.findByText('Into main on this Mac.')).toBeTruthy()
    expect(screen.getByText(/Reviewed by/)).toBeTruthy()
    expect(screen.getByText('The worktree is gone.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Push/ })).toBeNull()
  })

  it('names whose pull request parted from its branch, in a task of several', async () => {
    const changes = [pr('api', 1, { localHead: 'def456', diverged: { kind: 'moved', local: 0, onPullRequest: 2 } }), pr('web', 2)]
    const { onBringIn } = show(task({ changes }))
    // On its own stop's line, the one press beside it: the other repository's says nothing of it.
    expect(await screen.findAllByText('Its branch has parted from it')).toHaveLength(1)
    await userEvent.click(screen.getByRole('button', { name: 'Ask the lead to merge' }))
    expect(onBringIn).toHaveBeenCalledWith('https://github.com/kestrel/api/pull/1')
  })

  it('keeps a parted repository’s one press on its line where its merge was refused too', async () => {
    const changes = [pr('api', 1, { localHead: 'def456', diverged: { kind: 'moved', local: 0, onPullRequest: 2 } }), pr('web', 2)]
    const { onBringIn } = show(task({ changes }), {
      error: 'GitHub refused: the branch moved.',
      mergeRefused: 'https://github.com/kestrel/api/pull/1',
    })
    const [api] = within(screen.getByRole('list', { name: 'In the order they merge' })).getAllByRole('listitem')
    expect(api?.textContent).toMatch(/Not merged: GitHub refused: the branch moved\./)
    await userEvent.click(within(api ?? document.body).getByRole('button', { name: 'Ask the lead to merge' }))
    expect(onBringIn).toHaveBeenCalledWith('https://github.com/kestrel/api/pull/1')
  })

  it('says the lead is being asked from the press, and takes no second press meanwhile', async () => {
    const one = pr('api', 12, { localHead: 'def456', diverged: { kind: 'rewritten', local: 2, onPullRequest: 1 } })
    const { onBringIn } = show(task({ changes: [one] }), { pending: true, doing: `bring-in:${one.url}` })
    const asking = screen.getByRole('button', { name: 'Asking the lead…' })
    expect(asking.getAttribute('aria-busy')).toBe('true')
    await userEvent.click(asking)
    expect(onBringIn).not.toHaveBeenCalled()
  })

  it('names the earlier pull requests of each repository, and counts commits in none yet across them', async () => {
    const changes = [
      pr('api', 7, { state: 'merged' }),
      pr('api', 9, { state: 'merged' }),
      pr('web', 3, { state: 'merged' }),
      pr('docs', 5, { state: 'closed' }),
    ]
    const { onOpenChange } = show(task({ changes, unshipped: { commits: 2, add: 10, del: 2 } }))
    expect(await screen.findByText(/^Before this: api PR #7, merged on GitHub\./)).toBeTruthy()
    // In a task of several, they may be in a repository with no pull request yet: after none.
    expect(screen.getByText('2 commits aren’t in a pull request yet.')).toBeTruthy()
    expect(screen.getByText('PR #5 was closed on GitHub.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Open a new draft pull request' }))
    expect(onOpenChange).toHaveBeenCalled()
  })

  it('offers Merge when checks pass on a card whose task is not ready, by its pull request alone, as the parts menu does', async () => {
    const one = pr('api', 12, {
      checks: {
        outcome: 'running',
        passed: 0,
        failed: 0,
        running: 1,
        total: 1,
        failing: [],
        list: [{ name: 'test', state: 'running', summary: null }],
      },
    })
    const whenGreen = { waiting: vi.fn(() => false), back: vi.fn((): string | null => null), onPress: vi.fn(), onLeave: vi.fn() }
    show(task({ changes: [one], phase: 'running' }), { whenGreen })
    await userEvent.click(screen.getByRole('button', { name: 'Merge when checks pass' }))
    expect(whenGreen.onPress).toHaveBeenCalledWith(one.url, one.head ?? '')
  })

  describe('on a host Althar isn’t connected to', () => {
    /** fnt's own GitLab, which no one connected: its server, as asking it found it. */
    const GITLAB = { product: 'gitlab', name: 'GitLab', webUrl: 'https://gitlab.fnt.dev', connected: false } as const
    const page = (name: string) => `https://gitlab.fnt.dev/fnt/${name}/-/merge_requests/new?merge_request%5Bsource_branch%5D=althar%2Fx`
    const repo = (name: string, remote: { readonly pushed: boolean; readonly ahead: number | null } | null) => ({
      repository: `fnt/${name}`,
      name,
      branch: 'main',
      head: 'abc111',
      remote: remote === null ? null : { name: 'origin', branch: 'althar/x', newPullRequest: page(name), ...remote },
    })

    it('leads with connecting that host, says what it gives, and keeps the host’s page quiet, pushing first', async () => {
      const { onConnect, onPushBranch, onMergeHere } = show(
        task({ commits: 1, files: [FILE], here: [repo('engine', { pushed: true, ahead: 1 })] }, { host: GITLAB }),
      )
      const card = screen.getByRole('article', { name: snapshot().task.title })
      expect(within(card).getByText('Althar opens and follows its merge request once GitLab is connected.')).toBeTruthy()
      // Connecting leads; merging here is the quieter choice under it.
      const [lead] = within(card).getAllByRole('button', { name: /Connect GitLab|Merge into/ })
      expect(lead?.textContent).toBe('Connect GitLab')
      await userEvent.click(within(card).getByRole('button', { name: 'Connect GitLab' }))
      expect(onConnect).toHaveBeenCalledOnce()
      // GitLab lacks a commit: its page is pressed, not followed, and the branch goes up first.
      expect(within(card).queryByRole('link', { name: /Open on GitLab/ })).toBeNull()
      await userEvent.click(within(card).getByRole('button', { name: 'Push and open on GitLab' }))
      expect(onPushBranch).toHaveBeenCalledWith({ repository: 'fnt/engine', url: page('engine') })
      expect(onMergeHere).not.toHaveBeenCalled()
    })

    it('pushes nothing for the host’s page while the branch’s commits wait for Ship, and links it once its remote has them all', async () => {
      const held = { since: '2026-11-10T09:00:00.000Z', commits: 1 }
      const { onPushBranch } = show(
        task({ commits: 1, files: [FILE], held, here: [repo('engine', { pushed: true, ahead: 1 })] }, { host: GITLAB }),
      )
      const card = screen.getByRole('article', { name: snapshot().task.title })
      expect(within(card).getByText('Connect GitLab to ship these commits.')).toBeTruthy()
      expect(within(card).queryByRole('button', { name: /Push and open/ })).toBeNull()
      expect(within(card).queryByRole('link', { name: /Open on GitLab/ })).toBeNull()
      expect(onPushBranch).not.toHaveBeenCalled()
      cleanup()
      show(task({ commits: 1, files: [FILE], held, here: [repo('engine', { pushed: true, ahead: 0 })] }, { host: GITLAB }))
      expect(screen.getByRole('link', { name: 'Open on GitLab' }).getAttribute('href')).toBe(page('engine'))
    })

    it('links the host’s page as it is where its remote has all of the branch, opened as a page worked out from its remote', async () => {
      const opened = vi.spyOn(window, 'open').mockReturnValue(null)
      // A company's own GitLab over plain http, which the window's other links may not open.
      const plain = 'http://git.fnt.local/fnt/engine/-/merge_requests/new'
      const engine = repo('engine', { pushed: true, ahead: 0 })
      const remote = engine.remote === null ? null : { ...engine.remote, newPullRequest: plain }
      show(task({ commits: 1, files: [FILE], here: [{ ...engine, remote }] }, { host: { ...GITLAB, webUrl: 'http://git.fnt.local' } }))
      const link = screen.getByRole('link', { name: 'Open on GitLab' })
      expect(link.getAttribute('href')).toBe(plain)
      expect(screen.queryByRole('button', { name: /Push and open/ })).toBeNull()
      await userEvent.click(link)
      expect(opened).toHaveBeenCalledWith(plain, '_blank', THREAD_LINK_FEATURE)
      opened.mockRestore()
    })

    it('says what each repository of several needs: its commits, all of it, or none of a remote', () => {
      show(
        task(
          {
            commits: 3,
            files: [{ ...FILE, path: 'engine/src/debug.py' }],
            here: [repo('engine', { pushed: true, ahead: 1 }), repo('frontend', { pushed: false, ahead: 2 }), repo('notes', null)],
          },
          { host: GITLAB },
        ),
      )
      const card = screen.getByRole('article', { name: snapshot().task.title })
      expect(within(card).getByText('Althar opens and follows their merge requests once GitLab is connected.')).toBeTruthy()
      expect(within(card).getByText('1 commit not pushed')).toBeTruthy()
      expect(within(card).getByText('Not pushed yet')).toBeTruthy()
      expect(within(card).getByText('Only on this computer')).toBeTruthy()
      expect(within(card).getAllByRole('button', { name: 'Push and open on GitLab' })).toHaveLength(2)
    })

    it('offers no page of the host’s once it is connected: Althar opens it', () => {
      show(
        task({ commits: 1, files: [FILE], here: [repo('engine', { pushed: true, ahead: 0 })] }, { host: { ...GITLAB, connected: true } }),
      )
      expect(screen.queryByRole('link', { name: /Open on GitLab/ })).toBeNull()
      expect(screen.getByRole('button', { name: 'Open a draft pull request' })).toBeTruthy()
    })
  })

  it('offers a terminal in the checkout of the repository whose own changes hold a merge here back', async () => {
    const onOpenCheckout = vi.fn()
    const here = [
      { repository: 'fnt/engine', name: 'engine', branch: 'main', head: 'abc111' },
      { repository: 'fnt/frontend', name: 'frontend', branch: 'main', head: 'def222' },
    ]
    show(task({ commits: 1, files: [FILE], here }, { host: null }), {
      error: 'Your frontend’s main checkout has uncommitted changes to baseline.ts.',
      mergeBlocked: { repository: 'fnt/frontend', checkedOut: 'main' },
      onOpenCheckout,
    })
    expect(screen.getByRole('alert').textContent).toContain('Your frontend’s main checkout has uncommitted changes to baseline.ts.')
    await userEvent.click(within(screen.getByRole('alert')).getByRole('button', { name: 'Open a terminal there' }))
    expect(onOpenCheckout).toHaveBeenCalledWith({ repository: 'fnt/frontend', checkedOut: 'main' })
  })

  it('offers no terminal beside an error that isn’t a merge held back by the checkout', () => {
    const here = [{ repository: 'fnt/engine', name: 'engine', branch: 'main', head: 'abc111' }]
    show(task({ commits: 1, files: [FILE], here }, { host: null }), {
      error: 'origin refused the push.',
      mergeBlocked: null,
      onOpenCheckout: vi.fn(),
    })
    expect(within(screen.getByRole('alert')).queryByRole('button', { name: 'Open a terminal there' })).toBeNull()
  })

  it('says a merge is under way on its pull request before Ship meets it: in its queue, which Ship takes it out of', () => {
    const changes = [pr('api', 1533, { queued: true, localHead: 'def456', unpushed: 2 })]
    show(task({ changes, held: { since: '2026-11-10T09:00:00.000Z', commits: 2 } }))
    expect(
      screen.getByText('PR #1533 is in the merge queue, which locks its branch. Ship takes it out of the queue, then pushes.'),
    ).toBeTruthy()
    expect(screen.getByRole('button', { name: /^Ship/ })).toBeTruthy()
  })

  it('says new commits call off a merge waiting on its checks, before Ship sends them', () => {
    const changes = [pr('api', 1533, { localHead: 'def456', unpushed: 2 })]
    const whenGreen = { waiting: () => true, back: () => null, onPress: vi.fn(), onLeave: vi.fn() }
    show(task({ changes, held: { since: '2026-11-10T09:00:00.000Z', commits: 2 } }), { whenGreen })
    expect(screen.getByText('PR #1533 waits to merge once its checks pass. Shipping new commits calls that merge off.')).toBeTruthy()
  })

  describe('one merge wait, however it was asked for', () => {
    const running = pr('api', 1533, {
      checks: {
        outcome: 'running',
        passed: 0,
        failed: 0,
        running: 1,
        total: 1,
        failing: [],
        list: [{ name: 'merge queue', state: 'running', summary: null }],
      },
    })
    const atMerge = { route: { review: true, far: 'merge' as const }, at: 'merge' as const }
    const line = () => ({ waiting: vi.fn(() => false), back: vi.fn((): string | null => null), onPress: vi.fn(), onLeave: vi.fn() })

    it('shows a Ship waiting to merge on its checks once, with Don’t merge, and no Merge when checks pass beside it', async () => {
      const green = line()
      const routeShip = vi.fn()
      const snap = task({ changes: [running], phase: 'running', shipping: atMerge })
      show(snap, { whenGreen: mergeWaitOf(green, atMerge, [running], routeShip) })
      expect(screen.queryByRole('button', { name: 'Merge when checks pass' })).toBeNull()
      expect(screen.queryByRole('button', { name: /Accept and merge/ })).toBeNull()
      expect(screen.getAllByRole('button', { name: 'Don’t merge' })).toHaveLength(1)
      await userEvent.click(screen.getByRole('button', { name: 'Don’t merge' }))
      // The Ship stops at ready, as far as its route goes now; nothing was in the merge line to take out.
      expect(routeShip).toHaveBeenCalledWith({ review: true, far: 'ready' })
      expect(green.onLeave).not.toHaveBeenCalled()
    })

    it('lets go of it at once: the Ship called off, its pull request stands open and ready, offered again', () => {
      const green = line()
      const off = { ...atMerge, route: { review: true, far: 'ready' as const } }
      const snap = task({ changes: [running], phase: 'running', shipping: atMerge })
      show(snap, { ship: { shipRerouted: off.route }, whenGreen: mergeWaitOf(green, off, [running], vi.fn()) })
      expect(screen.queryByRole('button', { name: 'Don’t merge' })).toBeNull()
      expect(screen.queryByRole('button', { name: /Merges once checks pass/ })).toBeNull()
      expect(screen.getByRole('button', { name: 'Merge when checks pass' })).toBeTruthy()
    })

    it('calls off a merge-line wait and a Ship’s together, where both wait on the same pull request', async () => {
      const green = { ...line(), waiting: vi.fn(() => true) }
      const routeShip = vi.fn()
      show(task({ changes: [running], phase: 'running', shipping: atMerge }), {
        whenGreen: mergeWaitOf(green, atMerge, [running], routeShip),
      })
      await userEvent.click(screen.getByRole('button', { name: 'Don’t merge' }))
      expect(green.onLeave).toHaveBeenCalledWith(running.url)
      expect(routeShip).toHaveBeenCalledWith({ review: true, far: 'ready' })
    })

    it('never offers Merge when checks pass while a Ship goes as far as merged', () => {
      const pushing = { route: { review: true, far: 'merge' as const }, at: 'ready' as const }
      show(task({ changes: [running], phase: 'running', shipping: pushing }), {
        whenGreen: mergeWaitOf(line(), pushing, [running], vi.fn()),
      })
      expect(screen.queryByRole('button', { name: 'Merge when checks pass' })).toBeNull()
    })
  })
})
