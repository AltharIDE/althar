import { isoAfter } from '@althar/testing'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { Activity } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  API_CALLS,
  type AgentStatus,
  ApiError,
  codedError,
  type LimitCall,
  PAGE,
  type StuckStep,
  type ThreadSnapshot,
  nextGoal,
  socketCallsOf,
} from '@althar/contracts'
import { TaskStatus, TrackStep } from '@althar/ui/foundations'

import { text as stuckWords } from '../../../../src/renderer/features/task/calls/StuckCall'
import { lookedOf, noOutputsOf, readsOf } from '../../../../src/renderer/features/task/outputs/NoOutputsView'
import { conflictsOf } from '../../../../src/renderer/features/task/Outputs'
import { elapsedOf, openingFace, statusOf, stepsOf, TaskView, tookOf } from '../../../../src/renderer/features/task/TaskView'
import { useTask } from '../../../../src/renderer/features/task/useTask'
import { numberOf, reachOf, reviewedUnfurl } from '../../../../src/renderer/features/task/thread/ReviewCard'
import {
  agents,
  card,
  change,
  changed,
  fakeClient,
  fakeHost,
  fakePagesHost,
  items,
  NOW,
  models,
  remoteConnection,
  snapshot,
  status,
  streamed,
  usual,
} from '../../../fixtures'
import { type ChangedFile, THREAD_LINK_FEATURE, type ThreadItem } from '@althar/contracts'
import type { PageState } from '../../../../src/main/browser/page'
import { forgetPages, pages } from '../../../../src/renderer/features/browser/pages'
import { forgetChosenFaces } from '../../../../src/renderer/features/task/chosenFaces'
import { clock } from '../../../../src/renderer/shared/words/time'
import type { Client } from '../../../../src/renderer/data/client'
import { reads } from '../../../../src/renderer/data/reads'
import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { servicesFor, withServices } from '../../../render'

function Task({ onBack = vi.fn(), onRules }: { onBack?: () => void; onRules?: () => void }) {
  return <TaskView model={useTask('th1')} onBack={onBack} {...(onRules === undefined ? {} : { onRules })} />
}

/** A PNG's signature and header, 1 by 1: enough for the window to read it as one. */
const PNG = new Uint8Array([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0,
])

const thread = (overrides: Partial<ThreadSnapshot> = {}) =>
  snapshot({
    items: [
      items.you('Add a retry'),
      items.thinks('Where is the call?'),
      items.tool({ locations: [{ path: '/w/kestrel/src/checkout.ts' }] }),
      items.says('Found **it**.', 'claude-code', 'reply'),
      items.plan([{ content: 'Write the test', status: 'completed' }]),
      items.notice({ severity: 'warning', title: 'Context is filling up' }),
      items.notice({ source: 'runtime', title: 'Codex took over from Claude Code.' }, null),
      items.says('Carrying on.', 'codex'),
    ],
    ...overrides,
  })

const running = (overrides: Partial<ThreadSnapshot> = {}) => {
  const base = thread(overrides)
  return { ...base, session: base.session === null ? null : { ...base.session, turnRunning: true } }
}

/** A task standing as given, with its menu open: the client, the view, and each item the menu offers, by its name. */
const taskMenu = async (task: Partial<ThreadSnapshot['task']>, session?: ThreadSnapshot['session']) => {
  const { client } = fakeClient({
    getThread: vi.fn(async () => thread({ task: { ...thread().task, ...task }, ...(session === undefined ? {} : { session }) })),
  })
  const view = withServices(<Task />, client)
  await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
  // An item's name is its label, without what it says it does.
  // Renaming is in every task's menu, and has its own test.
  const offered = (await screen.findAllByRole('menuitem'))
    .map((item) => document.getElementById(item.getAttribute('aria-labelledby') ?? '')?.textContent)
    .filter((name) => name !== 'Rename')
  return { client, view, offered }
}

/** How many times the screen read its thread's head, without its items: the store reads them, through the same call here. */
const headReads = (client: Client) => vi.mocked(client.getThread).mock.calls.filter(([ask]) => ask.limit === 0).length

describe('a task', () => {
  it('is seen once as its screen opens, however often it reads its thread again', async () => {
    const { client, emit } = fakeClient({ getThread: vi.fn(async () => thread()) })
    withServices(<Task />, client)
    expect(await screen.findByText('Carrying on.')).toBeTruthy()
    await waitFor(() => expect(client.seeTask).toHaveBeenCalledWith({ taskId: snapshot().task.id }))
    const read = headReads(client)
    act(() => emit(changed('task', snapshot().task.id)))
    await waitFor(() => expect(headReads(client)).toBe(read + 1))
    expect(client.seeTask).toHaveBeenCalledTimes(1)
  })

  it('is seen again as it becomes ready in front of the person, however quickly it finished', async () => {
    let now = thread()
    const { client, emit } = fakeClient({ getThread: vi.fn(async () => now) })
    withServices(<Task />, client)
    expect(await screen.findByText('Carrying on.')).toBeTruthy()
    await waitFor(() => expect(client.seeTask).toHaveBeenCalledTimes(1))
    // Started and finished between two reads: never seen running here, it is ready now.
    now = thread({ task: { ...thread().task, phase: 'ready' } })
    act(() => emit(changed('task', snapshot().task.id)))
    await waitFor(() => expect(client.seeTask).toHaveBeenCalledTimes(2))
  })

  it('waits, finished and not a change, for the person: Done and Keep for later beside where it stands, and a suggestion Tab takes', async () => {
    const steps = [{ key: 'implement' as const, agentId: 'claude-code', model: null, skipped: false }]
    let now = thread({ task: { ...thread().task, kind: 'plain', phase: 'ready', steps } })
    const { client, emit } = fakeClient({ getThread: vi.fn(async () => now) })
    withServices(<Task />, client)
    const header = await screen.findByRole('banner', { name: thread().task.title })
    expect(within(header).getByText('Finished')).toBeTruthy()
    // Its steps all done, no bar of them beside Done.
    expect(within(header).queryByRole('list', { name: 'Steps' })).toBeNull()
    // Opening it moved nothing: only seen.
    await waitFor(() => expect(client.seeTask).toHaveBeenCalled())
    expect(client.markTaskDone).not.toHaveBeenCalled()
    await userEvent.click(within(header).getByRole('button', { name: 'Keep for later' }))
    expect(client.keepTaskForLater).toHaveBeenCalledWith({ taskId: snapshot().task.id })
    await userEvent.click(within(header).getByRole('button', { name: 'Done' }))
    expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: snapshot().task.id })
    // The composer suggests what it is most likely told: Tab takes it, and nothing goes until Enter.
    const field = screen.getByRole('textbox', { name: /./ })
    expect(field.getAttribute('placeholder')).toBe('Mark this as done')
    await userEvent.click(field)
    await userEvent.keyboard('{Tab}')
    expect((field as HTMLTextAreaElement).value).toBe('Mark this as done')
    expect(client.send).not.toHaveBeenCalled()
    // Kept for later, it says so, with Done alone beside it.
    now = thread({ task: { ...thread().task, kind: 'plain', phase: 'kept' } })
    act(() => emit(changed('task', snapshot().task.id)))
    expect(await within(header).findByText('Kept for later')).toBeTruthy()
    expect(within(header).queryByRole('button', { name: 'Keep for later' })).toBeNull()
    expect(within(header).getByRole('button', { name: 'Done' })).toBeTruthy()
  })

  it('offers a review posted and answered since Done and Keep for later, as Finished, with the suggestion', async () => {
    const reviewing = {
      product: 'github' as const,
      repository: 'kestrel/api',
      number: 1200,
      url: 'https://github.com/kestrel/api/pull/1200',
      title: 'Retry webhooks',
      author: 'ninemate',
      outside: false,
      additions: 1,
      deletions: 0,
      findings: 0,
      blocking: 0,
      verdict: 'comment' as const,
      posted: { url: 'https://github.com/kestrel/api/pull/1200#pullrequestreview-1', at: '2026-10-14T09:00:00.000Z' },
      waiting: false,
    }
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...thread().task, kind: 'review', phase: 'ready', review: reviewing } })),
    })
    withServices(<Task />, client)
    const header = await screen.findByRole('banner', { name: thread().task.title })
    expect(within(header).getByText('Finished')).toBeTruthy()
    await userEvent.click(within(header).getByRole('button', { name: 'Done' }))
    expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: snapshot().task.id })
    expect(within(header).getByRole('button', { name: 'Keep for later' })).toBeTruthy()
    expect(screen.getByRole('textbox', { name: /./ }).getAttribute('placeholder')).toBe('Mark this as done')
  })

  it('offers a drafted review Keep for later alone, and a change neither', async () => {
    const review = fakeClient({ getThread: vi.fn(async () => thread({ task: { ...thread().task, kind: 'review', phase: 'ready' } })) })
    const first = withServices(<Task />, review.client)
    const header = await screen.findByRole('banner', { name: thread().task.title })
    expect(within(header).getByRole('button', { name: 'Keep for later' })).toBeTruthy()
    expect(within(header).queryByRole('button', { name: 'Done' })).toBeNull()
    first.unmount()
    // A change with its pull request open waits on that: nothing to keep.
    const opened = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...thread().task, kind: 'change', phase: 'ready', changes: [change()] } })),
    })
    withServices(<Task />, opened.client)
    const again = await screen.findByRole('banner', { name: thread().task.title })
    expect(within(again).queryByRole('button', { name: 'Keep for later' })).toBeNull()
  })

  it('offers Keep for later to a prototype that ended on its branch, with no pull request open', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...thread().task, kind: 'change', phase: 'ready', changes: [] } })),
    })
    withServices(<Task />, client)
    const header = await screen.findByRole('banner', { name: thread().task.title })
    await userEvent.click(within(header).getByRole('button', { name: 'Keep for later' }))
    expect(client.keepTaskForLater).toHaveBeenCalledWith({ taskId: snapshot().task.id })
    expect(within(header).queryByRole('button', { name: 'Done' })).toBeNull()
  })

  it('opens whether or not seeing it goes through', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread()),
      seeTask: vi.fn(async () => Promise.reject(new ApiError({ reason: 'NotFound', message: 'No such task.' }))),
    })
    withServices(<Task />, client)
    expect(await screen.findByText('Carrying on.')).toBeTruthy()
    await waitFor(() => expect(client.seeTask).toHaveBeenCalledTimes(1))
    expect(screen.queryByText('No such task.')).toBeNull()
  })

  it('catches up on what changed between its route reading it and its first listening', async () => {
    const meanwhile = items.says('Said meanwhile', 'claude-code', 'i-meanwhile')
    const getThread = vi
      .fn()
      .mockResolvedValueOnce(thread())
      .mockResolvedValue(thread({ items: [...thread().items, meanwhile] }))
    const { client, emit } = fakeClient({ getThread })
    const services = servicesFor(client)
    // The route's loader reads the thread; an item arrives before the screen has mounted and listens.
    await services.cache.fetchQuery(reads(client).thread('th1'))
    act(() => emit(changed('thread_item', 'i-meanwhile')))
    render(
      <ServicesProvider value={services}>
        <Task />
      </ServicesProvider>,
    )
    expect(await screen.findByText('Said meanwhile')).toBeTruthy()
    // Read again whole as it showed, beside reading what it changed.
    expect(getThread.mock.calls.filter(([read]) => read.limit === undefined)).toHaveLength(2)
  })

  it('reads what it changed from git as it opens, and again as its outputs or its changes show', async () => {
    const file: ChangedFile = { path: 'src/checkout.ts', from: null, status: 'modified', add: 4, del: 1, binary: false, uncommitted: false }
    const ready = thread({ task: { ...thread().task, phase: 'ready', files: [file] } })
    const { client } = fakeClient({ getThread: vi.fn(async () => ready) })
    withServices(<Task />, client)
    await screen.findByRole('heading', { name: 'Add a retry', level: 1 })
    const fresh = () => vi.mocked(client.getThread).mock.calls.filter(([read]) => read.fresh === true).length
    // Ready, it opens on its outputs: one read.
    await waitFor(() => expect(fresh()).toBe(1))
    ;(document.activeElement as HTMLElement | null)?.blur()
    await userEvent.keyboard('c')
    expect(fresh()).toBe(1)
    await userEvent.keyboard('o')
    await waitFor(() => expect(fresh()).toBe(2))
    // And the changes, over the window.
    await userEvent.keyboard('{Meta>}d{/Meta}')
    await waitFor(() => expect(fresh()).toBe(3))
  })

  it('shows its header and its thread', async () => {
    const onBack = vi.fn()
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    withServices(<Task onBack={onBack} />, client)
    await screen.findByRole('heading', { name: 'Add a retry', level: 1 })
    // The lead's model, by the name its agent gives it.
    expect((await screen.findAllByText('Claude Opus')).length).toBeGreaterThan(0)
    // Where it stands says only that: who leads it is the composer's to say, and its branch nothing in the bar acts on.
    expect(screen.getByRole('banner', { name: 'Add a retry' }).textContent).not.toMatch(/althar\/add-a-retry/)
    // Nothing made yet, the Outputs face is there all the same, and says so.
    await userEvent.click(screen.getByRole('radio', { name: /Outputs/ }))
    expect(screen.getByRole('heading', { name: 'Nothing changed yet' })).toBeTruthy()
    await userEvent.keyboard('c')
    // Work under way has no pull request to open yet.
    expect(screen.queryByRole('button', { name: 'Open a draft pull request' })).toBeNull()
    expect(screen.getByText('Idle')).toBeTruthy()
    expect(screen.getByText('it')).toBeTruthy()
    // The round is over: its work is one line, under what it said; Althar's news between rounds stands alone.
    expect(screen.queryByText('src/checkout.ts')).toBeNull()
    expect(screen.getByText('Codex took over from Claude Code.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /^Worked for 0s/ }))
    expect(screen.getByText('src/checkout.ts')).toBeTruthy()
    expect(screen.getByText('Write the test')).toBeTruthy()
    expect(screen.getByText('Context is filling up')).toBeTruthy()
    // Its rounds are named by model, the agent said on hover.
    expect(screen.getAllByText('gpt-5.2-codex').length).toBeGreaterThan(0)
    // A thought folds to its line, what it was about beside it; opened, all of it.
    expect(screen.getAllByText('Where is the call?')).toHaveLength(1)
    await userEvent.click(screen.getByRole('button', { name: /^Thought/ }))
    expect(screen.getAllByText('Where is the call?')).toHaveLength(2)
    // Escape, with nothing else open, goes back to the project.
    ;(document.activeElement as HTMLElement | null)?.blur()
    await userEvent.keyboard('{Escape}')
    expect(onBack).toHaveBeenCalled()
  })

  it('opens its thread with what the person asked for, and names its last lead when none runs', async () => {
    const base = snapshot()
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [items.says('On it.', 'codex')],
          task: {
            ...base.task,
            request: 'Add a retry with backoff so a flaky provider doesn’t fail the order',
            lead: { agentId: 'codex', model: 'gpt-5.2-codex', account: null },
          },
          session: null,
        }),
      ),
    })
    withServices(<Task />, client)
    const asked = await screen.findByText('Add a retry with backoff so a flaky provider doesn’t fail the order')
    // Said before anything the lead did.
    expect(asked.compareDocumentPosition(screen.getByText('On it.')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    // Stopped, the task is still led by who led it last, not by nobody.
    expect(screen.queryByText('No lead yet')).toBeNull()
    expect(screen.getAllByText('gpt-5.2-codex').length).toBeGreaterThan(0)
  })

  it('opens its thread with the screenshot and file the person sent with what they asked for, as the coordinator’s chat shows them', async () => {
    const base = snapshot()
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [items.says('On it.', 'codex')],
          task: {
            ...base.task,
            request: 'did we fix this already',
            requestPictures: [
              { digest: 'd'.repeat(64), mediaType: 'image/png', bytes: 2048, width: 640, height: 400, name: 'bug.png', unkept: null },
            ],
            requestFiles: [
              {
                id: 'inp_1:1',
                name: 'build.log',
                kind: 'file',
                mediaType: 'text/plain',
                bytes: 33,
                entries: null,
                path: '/tmp/coordinator/.althar/attachments/abc/build.log',
              },
            ],
          },
        }),
      ),
    })
    withServices(<Task />, client)
    await screen.findByText('did we fix this already')
    const shot = screen.getByRole('button', { name: 'View bug.png' })
    // With the person's words, before anything the lead did.
    expect(shot.compareDocumentPosition(screen.getByText('On it.')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(screen.getByText('build.log')).toBeTruthy()
    // The screenshot opens in the lightbox.
    await userEvent.click(shot)
    expect(await screen.findByRole('dialog')).toBeTruthy()
  })

  it('opens its thread with the screenshot the person sent with no words', async () => {
    const base = snapshot()
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [items.says('On it.', 'codex')],
          task: {
            ...base.task,
            request: null,
            requestPictures: [
              { digest: 'd'.repeat(64), mediaType: 'image/png', bytes: 2048, width: 640, height: 400, name: 'bug.png', unkept: null },
            ],
          },
        }),
      ),
    })
    withServices(<Task />, client)
    const shot = await screen.findByRole('button', { name: 'View bug.png' })
    expect(shot.compareDocumentPosition(screen.getByText('On it.')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it('reviews someone else’s pull request: opens with it, says what its lead can reach, and posts its draft only as the person says', async () => {
    const base = snapshot()
    const review = {
      product: 'github' as const,
      repository: 'kestrel/api',
      number: 1212,
      url: 'https://github.com/kestrel/api/pull/1212',
      title: 'Honour Retry-After on refund webhooks',
      author: 'ninemate',
      outside: true,
      additions: 58,
      deletions: 20,
      findings: 2,
      blocking: 1,
      verdict: null,
      posted: null,
    }
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [items.says('It needs a test.'), items.review()],
          task: {
            ...base.task,
            title: 'Review #1212: Honour Retry-After on refund webhooks',
            request: 'Review this one',
            review,
            phase: 'ready',
          },
        }),
      ),
    })
    withServices(<Task />, client)
    // Its thread opens with what the person asked, and the pull request under it.
    await screen.findByText('Review this one')
    // Drafted, its header says so: the review is the person's to post.
    expect(screen.getByText('Review drafted')).toBeTruthy()
    expect(screen.getAllByText('Honour Retry-After on refund webhooks').length).toBeGreaterThan(1)
    // Under its header, what its lead can reach: from outside, no network.
    const reach = screen.getByLabelText('What this review’s lead can reach')
    expect(
      within(reach)
        .getAllByRole('button')
        .map((one) => one.textContent),
    ).toEqual(['Reads ninemate’s branch', 'runs nothing of it', 'no network', 'posts nothing until you do'])
    await userEvent.click(within(reach).getByRole('button', { name: 'no network' }))
    expect(await screen.findByText(/^From outside the team\. The agent sees its code/)).toBeTruthy()
    await userEvent.keyboard('{Escape}')

    // Its draft: from outside, the lead would approve, and no verdict is chosen for the person.
    const card = screen.getByRole('article', { name: /Review draft · GitHub · kestrel\/api #1212/ })
    expect(within(card).getByText('ninemate, from a fork · drafted by Claude Code')).toBeTruthy()
    for (const radio of within(card).getAllByRole('radio')) expect(radio.getAttribute('aria-checked')).toBe('false')
    await userEvent.click(within(card).getByRole('button', { name: 'Post review' }))
    expect(client.postReviewDraft).not.toHaveBeenCalled()
    await userEvent.click(within(card).getByRole('radio', { name: 'Request changes' }))
    expect(client.changeReviewDraft).toHaveBeenCalledWith({ draftId: 'rdr_1', verdict: 'changes' })
    await userEvent.click(within(card).getByRole('switch', { name: 'Keep the comment on src/retry.ts:57' }))
    expect(client.changeReviewDraft).toHaveBeenCalledWith({ draftId: 'rdr_1', comments: [{ id: 'c2', kept: false }] })
    await userEvent.click(within(card).getByRole('button', { name: 'Edit' }))
    await userEvent.type(screen.getByRole('textbox', { name: 'Summary' }), ' Soon.')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(client.changeReviewDraft).toHaveBeenLastCalledWith({
      draftId: 'rdr_1',
      summary: 'The fix is **right**, but it needs a test. Soon.',
      comments: [
        { id: 'c1', body: 'Nothing covers the cap.' },
        { id: 'c2', body: 'Nit: seconds.' },
      ],
    })
    await userEvent.click(screen.getByRole('button', { name: 'Discard' }))
    expect(client.discardReviewDraft).toHaveBeenCalledWith({ draftId: 'rdr_1' })
  })

  it('keeps the form of a review draft on what the person wrote where it didn’t take the save', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ items: [items.says('It needs a test.'), items.review()] })) })
    vi.mocked(client.changeReviewDraft).mockRejectedValueOnce(new ApiError({ reason: 'SqlError', message: 'Althar couldn’t record that.' }))
    withServices(<Task />, client)
    const card = await screen.findByRole('article', { name: /Review draft/ })
    await userEvent.click(within(card).getByRole('button', { name: 'Edit' }))
    await userEvent.type(screen.getByRole('textbox', { name: 'Summary' }), ' Soon.')
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(await screen.findByText('Althar couldn’t record that.')).toBeTruthy()
    expect(screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Summary' }).value).toMatch(/ Soon\.$/)
    await userEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() => expect(screen.queryByRole('textbox', { name: 'Summary' })).toBeNull())
    expect(client.changeReviewDraft).toHaveBeenCalledTimes(2)
  })

  it('says a team’s review reads with the network, and posts once drafted where the person’s setting says so', () => {
    const team = {
      product: 'github' as const,
      repository: 'kestrel/api',
      number: 7,
      url: 'https://github.com/kestrel/api/pull/7',
      title: 'Tidy',
      author: 'ana',
      outside: false,
      additions: null,
      deletions: null,
      findings: 0,
      blocking: 0,
      verdict: null,
      posted: null,
    }
    expect(reachOf(team, false).map((one) => one.words)).toEqual(['Reads ana’s branch', 'runs nothing of it', 'posts nothing until you do'])
    expect(reachOf(team, true).at(-1)).toMatchObject({
      words: 'posts once drafted',
      means: expect.stringMatching(/Change it in Settings\.$/),
    })
    // From outside, the setting changes nothing: it waits for the person.
    expect(reachOf({ ...team, outside: true }, true).map((one) => one.words)).toContain('posts nothing until you do')
    expect(numberOf('gitlab', 4)).toBe('!4')
    expect(reviewedUnfurl(team)).toMatchObject({ kind: 'change', key: 'PR #7', state: 'open', repository: 'kestrel/api' })
  })

  it('files an issue at once from its card and has later ones filed at once, or asks first again, said to the coordinator', async () => {
    const base = snapshot()
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [
            items.draft({ draftId: 'idr_1', title: 'Refunds skip the limiter', fields: [{ field: 'milestone', to: 'Beta' }] }),
            items.draft({
              draftId: 'idr_2',
              title: 'Filed at once',
              state: 'filed',
              direct: true,
              issue: { key: 'KES-4', url: 'https://linear.app/m/issue/KES-4' },
              leftOff: ['Label “nonesuch”: Linear left it off.'],
            }),
          ],
          task: { ...base.task, phase: 'waiting' },
        }),
      ),
    })
    withServices(<Task />, client)
    const first = (await screen.findByRole('heading', { name: 'Refunds skip the limiter' })).closest('article') as HTMLElement
    expect(within(first).getByText('Milestone: Beta · Labels: payments')).toBeTruthy()
    await userEvent.click(within(first).getByRole('button', { name: 'Always file at once' }))
    expect(client.fileIssueDraft).toHaveBeenCalledWith({ draftId: 'idr_1' })
    expect(client.preferIssueCards).toHaveBeenCalledWith({ threadId: expect.any(String), atOnce: true })
    expect(screen.getByText('Left off: Label “nonesuch”: Linear left it off.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Always ask first' }))
    expect(client.preferIssueCards).toHaveBeenLastCalledWith({ threadId: expect.any(String), atOnce: false })
  })

  it('says whether the task does all of its issue or only part, and changes it', async () => {
    const base = snapshot()
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          task: {
            ...base.task,
            issue: {
              product: 'linear',
              ref: 'KES-231',
              key: 'KES-231',
              title: 'Rate-limit refunds',
              url: 'https://linear.app/m/issue/KES-231',
              status: { name: 'Todo', category: 'todo' },
              priority: null,
              container: 'Kestrel',
            },
          },
        }),
      ),
    })
    withServices(<Task />, client)
    await screen.findByRole('radiogroup', { name: 'What merging does to KES-231' })
    expect(screen.getByRole('radio', { name: 'Closes it' }).getAttribute('aria-checked')).toBe('true')
    const part = screen.getByRole('radio', { name: 'Part of it' })
    await userEvent.click(part)
    await waitFor(() => expect(client.setTaskIssuePart).toHaveBeenCalledWith({ taskId: base.task.id, partOf: true, issue: 'KES-231' }))
  })

  it('heads its thread with each issue it came from, on any tracker, each with its own switch, shown at once', async () => {
    const base = snapshot()
    const issue = (product: 'linear' | 'github', key: string, ref = key) => ({
      product,
      ref,
      key,
      title: `Work for ${key}`,
      url: `https://example.com/${key}`,
      status: { name: 'Todo', category: 'todo' as const },
      priority: null,
      container: null,
    })
    let answer: () => void = () => {}
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          task: {
            ...base.task,
            issue: issue('linear', 'DEV-211'),
            fromIssues: [issue('linear', 'DEV-211'), { ...issue('github', '#37', 'kestrel/api#37'), partOf: true }],
          },
        }),
      ),
      setTaskIssuePart: vi.fn(() => new Promise<void>((resolve) => (answer = resolve))),
    })
    withServices(<Task />, client)
    const part = (group: HTMLElement) => within(group).getByRole('radio', { name: 'Part of it' })
    const first = part(await screen.findByRole('radiogroup', { name: 'What merging does to DEV-211' }))
    const second = part(screen.getByRole('radiogroup', { name: 'What merging does to #37' }))
    expect(first.getAttribute('aria-checked')).toBe('false')
    expect(second.getAttribute('aria-checked')).toBe('true')
    await userEvent.click(first)
    // Shown at once, before Althar answers; for that one issue alone, by its ref.
    expect(first.getAttribute('aria-checked')).toBe('true')
    expect(second.getAttribute('aria-checked')).toBe('true')
    expect(client.setTaskIssuePart).toHaveBeenCalledWith({ taskId: base.task.id, partOf: true, issue: 'DEV-211' })
    answer()
  })

  it('switches one of two issues sharing a key on its own, by the task’s tie to it', async () => {
    const base = snapshot()
    const issue = (product: 'linear' | 'jira_cloud', link: string) => ({
      product,
      ref: 'DEV-37',
      key: 'DEV-37',
      title: `DEV-37 on ${product}`,
      url: `https://example.com/${product}/DEV-37`,
      status: { name: 'Todo', category: 'todo' as const },
      priority: null,
      container: null,
      link,
    })
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          task: {
            ...base.task,
            issue: issue('linear', 'xlink_linear'),
            fromIssues: [issue('linear', 'xlink_linear'), issue('jira_cloud', 'xlink_jira')],
          },
        }),
      ),
      setTaskIssuePart: vi.fn(() => new Promise<void>(() => {})),
    })
    withServices(<Task />, client)
    await screen.findAllByRole('radiogroup', { name: 'What merging does to DEV-37' })
    const [linear, jira] = screen
      .getAllByRole('radiogroup', { name: 'What merging does to DEV-37' })
      .map((group) => within(group).getByRole('radio', { name: 'Part of it' }))
    await userEvent.click(jira as HTMLElement)
    expect(jira?.getAttribute('aria-checked')).toBe('true')
    expect(linear?.getAttribute('aria-checked')).toBe('false')
    expect(client.setTaskIssuePart).toHaveBeenCalledWith({ taskId: base.task.id, partOf: true, issue: 'xlink_jira' })
  })

  it('says nothing of its issue’s merge where it ends with no pull request', async () => {
    const base = snapshot()
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          task: {
            ...base.task,
            end: 'none',
            changes: [],
            issue: {
              product: 'linear',
              ref: 'KES-231',
              key: 'KES-231',
              title: 'Rate-limit refunds',
              url: 'https://linear.app/m/issue/KES-231',
              status: { name: 'Todo', category: 'todo' },
              priority: null,
              container: 'Kestrel',
            },
          },
        }),
      ),
    })
    withServices(<Task />, client)
    await screen.findByText('Rate-limit refunds')
    expect(screen.queryByRole('radiogroup', { name: 'What merging does to KES-231' })).toBeNull()
  })

  it('shows the issues its lead drafted as cards in the thread, files them one by one or all at once, and waits on the person', async () => {
    const base = snapshot()
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [
            // A card written before drafts said their revision: its File says none, as a window from before did.
            items.draft({ draftId: 'idr_1', title: 'Refunds skip the limiter' }),
            items.draft({ draftId: 'idr_2', title: 'Checkout logs no request ids', revision: 2 }),
            items.draft({
              draftId: 'idr_3',
              title: 'Old',
              state: 'filed',
              issue: { key: 'KES-3', url: 'https://linear.app/m/issue/KES-3' },
            }),
          ],
          task: { ...base.task, phase: 'waiting' },
        }),
      ),
    })
    withServices(<Task />, client)
    const first = (await screen.findByRole('heading', { name: 'Refunds skip the limiter' })).closest('article')
    await userEvent.click(within(first as HTMLElement).getByRole('button', { name: 'File issue' }))
    expect(client.fileIssueDraft).toHaveBeenCalledWith({ draftId: 'idr_1' })
    await userEvent.click(within(first as HTMLElement).getByRole('button', { name: 'Discard' }))
    expect(client.discardIssueDraft).toHaveBeenCalledWith({ draftId: 'idr_1' })
    // Two wait: one press files both, in order; the one filed already isn't counted.
    await userEvent.click(screen.getByRole('button', { name: 'File all 2' }))
    await waitFor(() => expect(client.fileIssueDraft).toHaveBeenLastCalledWith({ draftId: 'idr_2', revision: 2 }))
    expect(client.fileIssueDraft).toHaveBeenCalledTimes(3)
    expect(screen.getByRole('link', { name: /KES-3/ }).getAttribute('href')).toBe('https://linear.app/m/issue/KES-3')
    // The header says what it waits for, though no call does.
    expect(statusOf(thread({ items: [items.draft()], task: { ...base.task, phase: 'waiting' } }))).toEqual({
      status: TaskStatus.Yours,
      state: 'Issues to file',
    })
  })

  it('applies or discards a change to its issue from its card, comments show as a line, and the header says it waits', async () => {
    const base = snapshot()
    const one = (key: string, changes: ReadonlyArray<{ field: 'status' | 'comment'; to: string }>) => ({
      product: 'linear' as const,
      tracker: 'Linear',
      key,
      url: `https://linear.app/m/issue/${key}`,
      title: 'Rate-limit refunds like charges',
      changes,
      applied: null,
      error: null,
    })
    const waiting = thread({
      items: [
        items.changes({
          changesId: 'ich_1',
          note: 'PR #1 opened.',
          issues: [one('KES-231', [{ field: 'status', to: 'In Review' }])],
        }),
        items.changes({
          changesId: 'ich_2',
          state: 'applied',
          direct: true,
          issues: [one('KES-231', [{ field: 'comment', to: 'Refunds share the charge limiter now.' }])],
        }),
      ],
      task: { ...base.task, phase: 'waiting' },
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => waiting) })
    withServices(<Task />, client)
    const card = within(await screen.findByRole('article', { name: 'Issue changes · Linear' }))
    expect(card.getByText('PR #1 opened.')).toBeTruthy()
    expect(
      card.getByText((_, node) => node?.tagName === 'SPAN' && node.textContent === 'Status In Review' && node.childElementCount > 0),
    ).toBeTruthy()
    await userEvent.click(card.getByRole('button', { name: 'Apply' }))
    expect(client.applyIssueChanges).toHaveBeenCalledWith({ changesId: 'ich_1' })
    await userEvent.click(card.getByRole('button', { name: 'Discard' }))
    expect(client.discardIssueChanges).toHaveBeenCalledWith({ changesId: 'ich_1' })
    // The lead's comment, posted at once: a line.
    expect(screen.getByText('Commented on')).toBeTruthy()
    expect(screen.getByText('Refunds share the charge limiter now.')).toBeTruthy()
    expect(statusOf(waiting)).toEqual({ status: TaskStatus.Yours, state: 'Issue changes to apply' })
  })

  it('posts a review draft whose verdict stands chosen, and folds a posted one to its link', async () => {
    const base = snapshot()
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [
            items.review({ outside: false, fork: false, suggested: 'comment', verdict: 'comment', drafter: null, account: null }),
            items.review({
              draftId: 'rdr_2',
              state: 'posted',
              verdict: 'changes',
              review: { url: 'https://github.com/kestrel/api/pull/1212#pullrequestreview-9', at: '2026-09-29T11:00:00.000Z' },
            }),
          ],
          task: { ...base.task, request: null },
        }),
      ),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Post review' }))
    expect(client.postReviewDraft).toHaveBeenCalledWith({ draftId: 'rdr_1' })
    expect(screen.getByText('The lead suggests Comment')).toBeTruthy()
    expect(screen.getByRole('link', { name: /Open on GitHub/ }).getAttribute('href')).toBe(
      'https://github.com/kestrel/api/pull/1212#pullrequestreview-9',
    )
    // Not a review task: no reach under its header.
    expect(screen.queryByLabelText('What this review’s lead can reach')).toBeNull()
  })

  it('posts a review and files an issue as their cards showed them, and shows a draft that changed since for another press', async () => {
    const base = snapshot()
    const review = items.review({ outside: false, fork: false, verdict: 'comment', revision: 3 })
    const issue = items.draft({ draftId: 'idr_1', title: 'Refunds skip the limiter', revision: 1 })
    // Each as it is after a socket changed it, which the workspace says as it does.
    const since = {
      review: {
        ...items.review({ outside: false, fork: false, verdict: 'comment', summary: 'Changed from a socket.', revision: 4 }),
        id: review.id,
      },
      issue: { ...items.draft({ draftId: 'idr_1', title: 'Delete the refund tests', revision: 2 }), id: issue.id },
    }
    let now: ReadonlyArray<ThreadItem> = [review, issue]
    const { client, emit } = fakeClient({ getThread: vi.fn(async () => thread({ items: now, task: { ...base.task, request: null } })) })
    /** The socket's change to an item arrives: the store has it as it is now. */
    const changedBy = (item: ThreadItem) => {
      now = now.map((one) => (one.id === item.id ? item : one))
      act(() => emit(changed('thread_item', item.id, 'th1')))
    }
    vi.mocked(client.postReviewDraft).mockRejectedValueOnce(codedError({ _tag: 'DraftChanged', what: 'review' }))
    vi.mocked(client.fileIssueDraft).mockRejectedValueOnce(codedError({ _tag: 'DraftChanged', what: 'issue' }))
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Post review' }))
    expect(client.postReviewDraft).toHaveBeenCalledWith({ draftId: 'rdr_1', revision: 3 })
    // Refused, the draft shows as it is now, as its change arrives, with why, for the person to look again.
    changedBy(since.review)
    expect(await screen.findByText('Changed from a socket.')).toBeTruthy()
    expect(screen.getByText('The review draft changed since you looked. Look again, then post it.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Post review' }))
    await waitFor(() => expect(client.postReviewDraft).toHaveBeenLastCalledWith({ draftId: 'rdr_1', revision: 4 }))
    const card = (await screen.findByRole('heading', { name: 'Refunds skip the limiter' })).closest('article') as HTMLElement
    await userEvent.click(within(card).getByRole('button', { name: 'File issue' }))
    expect(client.fileIssueDraft).toHaveBeenCalledWith({ draftId: 'idr_1', revision: 1 })
    changedBy(since.issue)
    const again = (await screen.findByRole('heading', { name: 'Delete the refund tests' })).closest('article') as HTMLElement
    expect(screen.getByText('The issue draft changed since you looked. Look again, then file it.')).toBeTruthy()
    await userEvent.click(within(again).getByRole('button', { name: 'File issue' }))
    await waitFor(() => expect(client.fileIssueDraft).toHaveBeenLastCalledWith({ draftId: 'idr_1', revision: 2 }))
  })

  it('offers an automation’s first review to post with its next ones posting themselves, and only that first time', async () => {
    const base = snapshot()
    const review = { outside: false, fork: false, suggested: 'comment' as const, verdict: 'comment' as const, drafter: null, account: null }
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [
            items.review({ ...review, automation: { id: 'auto1', name: 'Morning review', postsReviews: false } }),
            items.review({ ...review, draftId: 'rdr_2', automation: { id: 'auto1', name: 'Morning review', postsReviews: true } }),
            items.review({
              ...review,
              draftId: 'rdr_3',
              state: 'failed',
              error: 'GitHub didn’t answer.',
              automation: { id: 'auto2', name: 'Night', postsReviews: false },
            }),
          ],
          task: { ...base.task, request: null },
        }),
      ),
    })
    withServices(<Task />, client)
    const fromNow = await screen.findAllByRole('button', { name: 'Post this automation’s reviews from now on' })
    // Once its reviews post themselves, or once one is on its way or failed, only Post is offered.
    expect(fromNow).toHaveLength(1)
    await userEvent.click(fromNow[0] as HTMLElement)
    // Posted first, as its card shows it; its next ones post themselves only once it went.
    await waitFor(() => expect(client.setAutomationPostsReviews).toHaveBeenCalledWith({ automationId: 'auto1', on: true }))
    expect(client.postReviewDraft).toHaveBeenCalledWith({ draftId: 'rdr_1' })
    expect(vi.mocked(client.postReviewDraft).mock.invocationCallOrder[0]).toBeLessThan(
      vi.mocked(client.setAutomationPostsReviews).mock.invocationCallOrder[0] ?? 0,
    )
  })

  it('turns an automation’s next reviews on to post themselves only once this one posted, and files the rest of File all', async () => {
    const base = snapshot()
    const review = { outside: false, fork: false, suggested: 'comment' as const, verdict: 'comment' as const, drafter: null, account: null }
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [
            items.review({ ...review, revision: 2, automation: { id: 'auto1', name: 'Morning review', postsReviews: false } }),
            items.draft({ draftId: 'idr_1', title: 'Refunds skip the limiter', revision: 1 }),
            items.draft({ draftId: 'idr_2', title: 'Checkout logs no request ids', revision: 1 }),
            items.draft({ draftId: 'idr_3', title: 'Webhooks retry forever', revision: 3 }),
          ],
          task: { ...base.task, request: null, phase: 'waiting' },
        }),
      ),
    })
    vi.mocked(client.postReviewDraft).mockRejectedValueOnce(codedError({ _tag: 'DraftChanged', what: 'review' }))
    vi.mocked(client.fileIssueDraft).mockImplementation(async ({ draftId }) => {
      if (draftId === 'idr_2') throw codedError({ _tag: 'DraftChanged', what: 'issue' })
    })
    withServices(<Task />, client)
    // Refused as it changed since, nothing turns on.
    await userEvent.click(await screen.findByRole('button', { name: 'Post this automation’s reviews from now on' }))
    await waitFor(() => expect(client.postReviewDraft).toHaveBeenCalledWith({ draftId: 'rdr_1', revision: 2 }))
    expect(await screen.findByText('The review draft changed since you looked. Look again, then post it.')).toBeTruthy()
    expect(client.setAutomationPostsReviews).not.toHaveBeenCalled()
    // File all files each but the one that changed, and says which it left.
    await userEvent.click(screen.getByRole('button', { name: 'File all 3' }))
    expect(
      await screen.findByText(
        '“Checkout logs no request ids” changed since you looked, so it wasn’t filed; the rest were. Look at it again, then file it.',
      ),
    ).toBeTruthy()
    expect(vi.mocked(client.fileIssueDraft).mock.calls.map(([asked]) => asked)).toEqual([
      { draftId: 'idr_1', revision: 1 },
      { draftId: 'idr_2', revision: 1 },
      { draftId: 'idr_3', revision: 3 },
    ])
  })

  it('starts a stopped task on its last lead and model, and not on an agent signed out since', async () => {
    const base = snapshot()
    const stopped = thread({
      task: { ...base.task, lead: { agentId: 'claude-code', model: 'claude-opus-5', account: null } },
      session: null,
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => stopped) })
    const first = withServices(<Task />, client)
    await waitFor(() => expect(client.status).toHaveBeenCalled())
    await userEvent.type(await screen.findByRole('textbox', { name: /^Tell .* something$/ }), 'Carry on{Enter}')
    await waitFor(() =>
      expect(client.startSession).toHaveBeenCalledWith(expect.objectContaining({ agentId: 'claude-code', model: 'claude-opus-5' })),
    )
    first.unmount()

    // Every agent signed out now: none is started that can't, the person is told why, and what they send waits.
    const out = { ...status, agents: status.agents.map((agent) => ({ ...agent, signIn: 'signed_out' as const })) }
    const again = fakeClient({ getThread: vi.fn(async () => stopped), status: vi.fn(async () => out) }).client
    withServices(<Task />, again)
    expect(await screen.findByText(/No agent is signed in\./)).toBeTruthy()
    await userEvent.type(screen.getByRole('textbox', { name: 'Tell the lead something' }), 'Carry on{Enter}')
    await waitFor(() => expect(again.send).toHaveBeenCalled())
    expect(again.startSession).not.toHaveBeenCalled()
  })

  it('shows its steps as a track, the one it is on by what it does, and how long it has run', async () => {
    const steps = [
      { key: 'implement' as const, agentId: 'claude-code', model: null, skipped: false },
      { key: 'review' as const, agentId: 'codex', model: null, skipped: false },
    ]
    const startedAt = new Date(Date.now() - 64 * 60_000).toISOString()
    const base = thread()
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({ ...base, task: { ...base.task, steps, step: 'review', startedAt } })),
    })
    withServices(<Task />, client)
    // Its lead waits while another agent reviews.
    expect(await screen.findByText('Reviewing')).toBeTruthy()
    const track = screen.getByRole('list', { name: 'Steps' })
    expect(
      within(track)
        .getAllByRole('listitem')
        .map((step) => step.textContent),
    ).toEqual(['Implement, done', 'Review, now'])
    // In the thread, the review running is a line at its end, with who reviews, and nothing of its thinking.
    const review = screen.getByText('Review', { selector: '[data-review] span' }).closest('[data-review]')
    expect(review?.querySelector('[aria-busy="true"]')).not.toBeNull()
    expect(within(review as HTMLElement).getByText('gpt-5.2-codex')).toBeTruthy()
    // While its plan runs, where it stands says who does each step, and how long it has run in all.
    const standing = screen.getByText('Reviewing').parentElement
    if (standing === null) throw new Error('Where it stands has no element of its own')
    act(() => standing.focus())
    const card = await screen.findByRole('tooltip')
    expect(card.textContent).toMatch(/Implement.*Claude Opus/)
    expect(card.textContent).toMatch(/1h 4m in all/)
  })

  it('names its branch and what of it isn’t pushed, pushes it quietly, and offers connecting its host, which opens its pull request', async () => {
    const file: ChangedFile = { path: 'src/checkout.ts', from: null, status: 'modified', add: 4, del: 1, binary: false, uncommitted: false }
    const page = 'https://github.com/kestrel/api/compare/main...althar/add-a-retry?expand=1'
    const at = (remote: { pushed: boolean; ahead: number | null }, phase: ThreadSnapshot['task']['phase'] = 'ready') => {
      const base = thread({ session: null })
      return {
        ...base,
        host: { product: 'github' as const, name: 'GitHub', webUrl: 'https://github.com', connected: false },
        task: {
          ...base.task,
          phase,
          files: [file],
          commits: 2,
          here: [
            {
              repository: 'kestrel',
              name: 'kestrel',
              branch: 'main',
              head: 'abc111',
              remote: { name: 'origin', branch: 'althar/add-a-retry', newPullRequest: page, ...remote },
            },
          ],
        },
      }
    }
    let stands: { pushed: boolean; ahead: number | null } = { pushed: false, ahead: null }
    // Before origin says where its branch is, nothing is said of what it has, and nothing offers to push.
    const unasked = withServices(<Task />, fakeClient({ getThread: vi.fn(async () => at(stands, 'running')) }).client)
    await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
    const unsaid = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(unsaid.getByText('althar/add-a-retry')).toBeTruthy()
    expect(unsaid.queryByText(/not pushed/)).toBeNull()
    expect(unsaid.queryByRole('button', { name: 'Push to origin' })).toBeNull()
    unasked.unmount()

    stands = { pushed: false, ahead: 2 }
    // Under way, its branch so far can go up already, quietly; its pull request waits for its lead to be done.
    const early = withServices(<Task />, fakeClient({ getThread: vi.fn(async () => at(stands, 'running')) }).client)
    await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
    const sofar = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(sofar.getByText('althar/add-a-retry')).toBeTruthy()
    expect(sofar.getByText('2 commits not pushed')).toBeTruthy()
    expect(sofar.getByRole('button', { name: 'Push to origin' })).toBeTruthy()
    expect(sofar.queryByRole('button', { name: 'Connect GitHub' })).toBeNull()
    early.unmount()

    // Ready: connecting GitHub is the button, as what opens its pull request; merging it here is the other way.
    const { client } = fakeClient({ getThread: vi.fn(async () => at(stands)) })
    const view = withServices(<Task />, client)
    const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(outputs.getByRole('button', { name: 'Merge into main on this Mac' })).toBeTruthy()
    expect(outputs.getByText('Althar opens and follows its pull request once GitHub is connected.')).toBeTruthy()
    expect(outputs.getByRole('button', { name: 'Connect GitHub' })).toBeTruthy()
    expect(outputs.queryByText(/Not on origin/)).toBeNull()
    // GitHub's own page, quietly: GitHub lacks two of its commits, so it is a press that pushes them first, not a link.
    expect(outputs.queryByRole('link', { name: /Open on GitHub/ })).toBeNull()
    expect(outputs.getByRole('button', { name: 'Push and open on GitHub' })).toBeTruthy()
    await userEvent.click(outputs.getByRole('button', { name: 'Push to origin' }))
    await waitFor(() =>
      expect(client.pushBranch).toHaveBeenCalledWith({ taskId: 't1', heads: [{ repository: 'kestrel', head: 'abc111' }] }),
    )
    view.unmount()

    // Pushed: nothing said of it, and its pull request is a press away on GitHub too.
    stands = { pushed: true, ahead: 0 }
    withServices(<Task />, client)
    const pushed = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(pushed.queryByText(/not pushed|origin/)).toBeNull()
    expect(pushed.getByRole('link', { name: /Open on GitHub/ }).getAttribute('href')).toBe(page)
    expect(pushed.queryByRole('button', { name: 'Push to origin' })).toBeNull()
    // Connecting it opens GitHub's own walk in, beside the outputs.
    await userEvent.click(pushed.getByRole('button', { name: 'Connect GitHub' }))
    const panel = await screen.findByRole('complementary', { name: 'Connect GitHub' })
    expect(await within(panel).findByRole('group', { name: 'Ways to connect GitHub' })).toBeTruthy()
    await userEvent.click(within(panel).getByRole('button', { name: /Close/ }))
    expect(screen.queryByRole('complementary', { name: 'Connect GitHub' })).toBeNull()
  })

  it('says nothing is missing with no remote at all, and there is no code host where its remote is on none Althar knows', async () => {
    const file: ChangedFile = { path: 'src/checkout.ts', from: null, status: 'modified', add: 4, del: 1, binary: false, uncommitted: false }
    const at = (remote: { name: string; newPullRequest: null; pushed: boolean; ahead: number } | null) => {
      const base = thread({ session: null })
      return {
        ...base,
        host: null,
        task: {
          ...base.task,
          phase: 'ready' as const,
          files: [file],
          commits: 2,
          here: [
            {
              repository: 'kestrel',
              name: 'kestrel',
              branch: 'main',
              head: 'abc111',
              remote: remote === null ? null : { ...remote, branch: 'althar/add-a-retry' },
            },
          ],
        },
      }
    }
    // No remote at all.
    const none = withServices(<Task />, fakeClient({ getThread: vi.fn(async () => at(null)) }).client)
    await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
    const alone = within(await screen.findByRole('article', { name: 'Add a retry' }))
    // Only on this computer, as its project is: merged here, with no line on what it lacks.
    expect(alone.queryByText(/No code host/)).toBeNull()
    expect(alone.getByRole('button', { name: 'Merge into main on this Mac' })).toBeTruthy()
    expect(alone.queryByRole('button', { name: /Connect|pull request/ })).toBeNull()
    none.unmount()

    // A remote on a host Althar doesn't know.
    withServices(
      <Task />,
      fakeClient({ getThread: vi.fn(async () => at({ name: 'origin', newPullRequest: null, pushed: false, ahead: 2 })) }).client,
    )
    const elsewhere = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(elsewhere.getByText('No code host: origin isn’t on a host Althar can open a pull request on.')).toBeTruthy()
    expect(elsewhere.getByRole('button', { name: 'Push to origin' })).toBeTruthy()
  })

  it('says why a push of its branch didn’t go, in the remote’s words', async () => {
    const base = thread({ session: null })
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({
        ...base,
        // Not connected: a push is the person's own git; connected, opening its pull request pushes it.
        host: { product: 'github' as const, name: 'GitHub', webUrl: 'https://github.com', connected: false },
        task: {
          ...base.task,
          phase: 'ready' as const,
          commits: 1,
          here: [
            {
              repository: 'kestrel',
              name: 'kestrel',
              branch: 'main',
              head: 'abc111',
              remote: { name: 'origin', branch: 'althar/add-a-retry', newPullRequest: null, pushed: false, ahead: 1 },
            },
          ],
        },
      })),
      pushBranch: vi.fn(async () =>
        Promise.reject(new ApiError({ reason: 'PushRefused', message: 'origin/althar/add-a-retry refused the push: protected branch.' })),
      ),
    })
    withServices(<Task />, client)
    const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
    await userEvent.click(outputs.getByRole('button', { name: 'Push to origin' }))
    expect(await outputs.findByText('origin/althar/add-a-retry refused the push: protected branch.')).toBeTruthy()
  })

  describe('a push of its branch that failed', () => {
    const failing = (why: string, message: string, detail: string, { phase = 'ready' as const, connected = false } = {}) => {
      const base = thread({ session: null })
      return fakeClient({
        getThread: vi.fn(async () => ({
          ...base,
          host: { product: 'gitlab' as const, name: 'GitLab', webUrl: 'https://gitlab.com', connected },
          task: {
            ...base.task,
            phase: phase as 'ready' | 'running',
            commits: 1,
            here: [
              {
                repository: 'engine',
                name: 'engine',
                branch: 'main',
                head: 'abc111',
                remote: { name: 'origin', branch: 'althar/set-up-character-image-folders', newPullRequest: null, pushed: false, ahead: 1 },
              },
            ],
          },
        })),
        pushBranch: vi.fn(async () => Promise.reject(new ApiError({ reason: 'PushRefused', message, why, detail }))),
      }).client
    }
    const pushIn = async () => {
      const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
      await userEvent.click(outputs.getByRole('button', { name: 'Push to origin' }))
      return outputs
    }

    it('says GitLab didn’t accept the sign-in, keeps git’s words behind Details, and leaves connecting to the card’s own button', async () => {
      const said =
        "remote: HTTP Basic: Access denied.\nfatal: Authentication failed for 'https://gitlab.com/acme/engine.git/'\nExit code 128."
      withServices(<Task />, failing('denied', 'GitLab didn’t accept your sign-in, so nothing was pushed.', said))
      const outputs = await pushIn()
      const alert = await outputs.findByRole('alert')
      await waitFor(() => expect(alert.textContent).toContain('GitLab didn’t accept your sign-in, so nothing was pushed.'))
      // git's own words stay out of the sentence until asked for.
      expect(alert.textContent).not.toContain('Authentication failed')
      expect(within(alert).queryByRole('button', { name: 'Try again' })).toBeNull()
      await userEvent.click(within(alert).getByRole('button', { name: 'Details' }))
      expect(alert.textContent).toContain("fatal: Authentication failed for 'https://gitlab.com/acme/engine.git/'")
      await userEvent.click(within(alert).getByRole('button', { name: 'Hide details' }))
      expect(alert.textContent).not.toContain('Authentication failed')
      // Connecting, which opens a pull request with Althar's sign-in in place of the push, is the card's: offered once.
      expect(within(alert).queryByRole('button', { name: 'Connect GitLab' })).toBeNull()
      expect(outputs.getAllByRole('button', { name: 'Connect GitLab' })).toHaveLength(1)
      await userEvent.click(outputs.getByRole('button', { name: 'Connect GitLab' }))
      expect(await screen.findByRole('complementary', { name: 'Connect GitLab' })).toBeTruthy()
    })

    it('once GitLab is connected, opens a pull request with Althar’s sign-in in place of the push that failed', async () => {
      withServices(<Task />, failing('denied', 'GitLab didn’t accept your sign-in, so nothing was pushed.', '', { connected: true }))
      const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
      expect(await outputs.findByRole('button', { name: 'Open a draft pull request' })).toBeTruthy()
      expect(outputs.queryByRole('button', { name: 'Connect GitLab' })).toBeNull()
    })

    it('says how to sign git in, with no Connect, where connecting wouldn’t change the push: a branch still being worked on', async () => {
      const message = 'GitLab didn’t accept your sign-in, so nothing was pushed. Sign git in to GitLab from a terminal, then try again.'
      withServices(<Task />, failing('denied', message, 'fatal: Authentication failed', { phase: 'running' as 'ready' }))
      // Under way, Outputs is a tab away.
      await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
      const outputs = await pushIn()
      const alert = await outputs.findByRole('alert')
      await waitFor(() => expect(alert.textContent).toContain(message))
      expect(outputs.queryByRole('button', { name: 'Connect GitLab' })).toBeNull()
    })

    it('says how to sign git in, with no Connect, for a push of what merged here', async () => {
      const message = 'GitLab didn’t accept your sign-in, so nothing was pushed. Sign git in to GitLab from a terminal, then try again.'
      const base = thread({ session: null })
      const { client } = fakeClient({
        getThread: vi.fn(async () => ({
          ...base,
          host: { product: 'gitlab' as const, name: 'GitLab', webUrl: 'https://gitlab.com', connected: false },
          task: {
            ...base.task,
            phase: 'settled' as const,
            merged: [{ repository: 'engine', name: 'engine', branch: 'main', remote: 'origin/main', ahead: 1 }],
          },
        })),
        pushHere: vi.fn(async () =>
          Promise.reject(new ApiError({ reason: 'PushRefused', message, why: 'denied', detail: 'fatal: Authentication failed' })),
        ),
      })
      withServices(<Task />, client)
      const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
      await userEvent.click(outputs.getByRole('button', { name: 'Push main to origin' }))
      const alert = await outputs.findByRole('alert')
      await waitFor(() => expect(alert.textContent).toContain(message))
      expect(within(alert).queryByRole('button', { name: 'Connect GitLab' })).toBeNull()
      expect(within(alert).getByRole('button', { name: 'Details' })).toBeTruthy()
    })

    it('says one it can’t name in a sentence of its own, with git’s words only under Details', async () => {
      const said = "fatal: unable to access 'https://gitlab.example.com/acme/engine.git/': SSL certificate problem\nExit code 128."
      withServices(<Task />, failing('failed', 'Althar couldn’t push to GitLab. What git said is under Details.', said))
      const alert = await (await pushIn()).findByRole('alert')
      await waitFor(() => expect(alert.textContent).toContain('Althar couldn’t push to GitLab. What git said is under Details.'))
      expect(alert.textContent).not.toContain('SSL certificate')
      await userEvent.click(within(alert).getByRole('button', { name: 'Details' }))
      expect(alert.textContent).toContain('SSL certificate problem')
    })

    it('offers trying again where GitLab couldn’t be reached', async () => {
      const client = failing('unreachable', 'Althar couldn’t reach GitLab, so nothing was pushed.', 'Could not resolve host: gitlab.com')
      withServices(<Task />, client)
      const alert = await (await pushIn()).findByRole('alert')
      expect(within(alert).queryByRole('button', { name: 'Connect GitLab' })).toBeNull()
      await userEvent.click(within(alert).getByRole('button', { name: 'Try again' }))
      await waitFor(() => expect(client.pushBranch).toHaveBeenCalledTimes(2))
    })

    it('offers trying again where it got no answer, as from a sign-in git couldn’t ask for, beside the card’s Connect', async () => {
      withServices(
        <Task />,
        failing('unanswered', 'GitLab didn’t answer in time, so the push was stopped.', 'Stopped after a minute with no answer.'),
      )
      const outputs = await pushIn()
      const alert = await outputs.findByRole('alert')
      expect(within(alert).getByRole('button', { name: 'Try again' })).toBeTruthy()
      expect(outputs.getAllByRole('button', { name: 'Connect GitLab' })).toHaveLength(1)
    })

    it('says a missing permission or a protected branch in words alone, where no press here puts it right', async () => {
      for (const [why, message] of [
        [
          'forbidden',
          'Your account can’t push to this repository on GitLab, so nothing was pushed. Push to a fork of it, or ask its owners for access.',
        ],
        [
          'protected',
          'The branch is protected on GitLab, so it didn’t take the push. Push to another branch or a fork, or ask its owners to let you push to it.',
        ],
      ] as const) {
        const view = withServices(<Task />, failing(why, message, 'remote: You are not allowed to push code to this project.'))
        const alert = await (await pushIn()).findByRole('alert')
        await waitFor(() => expect(alert.textContent).toContain(message))
        expect(within(alert).queryByRole('button', { name: 'Connect GitLab' })).toBeNull()
        expect(within(alert).queryByRole('button', { name: 'Try again' })).toBeNull()
        expect(within(alert).getByRole('button', { name: 'Details' })).toBeTruthy()
        view.unmount()
      }
    })
  })

  it('names each repository’s pull request page by its host, and says how far behind its remote is', async () => {
    const base = thread({ session: null })
    const repo = (name: string, page: string | null, pushed: boolean, ahead: number) => ({
      repository: name,
      name,
      branch: 'main',
      head: `${name}-head`,
      remote: { name: 'origin', branch: 'althar/add-a-retry', newPullRequest: page, pushed, ahead },
    })
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({
        ...base,
        host: null,
        task: {
          ...base.task,
          phase: 'ready' as const,
          commits: 3,
          files: [{ path: 'api/a.ts', from: null, status: 'modified' as const, add: 1, del: 0, binary: false, uncommitted: false }],
          here: [
            repo('api', 'https://gitlab.acme.dev/web/api/-/merge_requests/new?x', true, 1),
            repo('web', 'https://codeberg.org/me/web/compare/main...x', true, 2),
            repo('docs', 'https://git.example.org/me/docs/x', true, 0),
            { ...repo('tools', null, false, 0), remote: null },
          ],
        },
      })),
    })
    withServices(<Task />, client)
    const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
    // Its remote is behind by what each repository has that it doesn't, and each says its own.
    expect(outputs.getByText('3 commits not pushed')).toBeTruthy()
    expect(outputs.getByText('1 commit not pushed')).toBeTruthy()
    expect(outputs.getByText('2 commits not pushed')).toBeTruthy()
    expect(outputs.getByText('Only on this computer')).toBeTruthy()
    // Each one's page by its host: pushed first where its remote lacks some of it, a link where it has all of it.
    expect(outputs.getByRole('button', { name: 'Push and open on GitLab' })).toBeTruthy()
    expect(outputs.getByRole('button', { name: 'Push and open on Codeberg' })).toBeTruthy()
    expect(outputs.getByRole('link', { name: 'Open a pull request' })).toBeTruthy()
    // With no host Althar knows, nothing to connect.
    expect(screen.queryByRole('button', { name: /^Connect/ })).toBeNull()
    await userEvent.click(outputs.getByRole('button', { name: 'Push to origin' }))
    await waitFor(() =>
      expect(client.pushBranch).toHaveBeenCalledWith({
        taskId: 't1',
        heads: [
          { repository: 'api', head: 'api-head' },
          { repository: 'web', head: 'web-head' },
          { repository: 'docs', head: 'docs-head' },
        ],
      }),
    )
  })

  it('offers each repository’s pull request page, pushing its branch first where its remote lacks it, and opens it once pushed', async () => {
    const base = thread({ session: null })
    const repo = (name: string, page: string, pushed: boolean) => ({
      repository: name,
      name,
      branch: 'main',
      head: `${name}-head`,
      remote: { name: 'origin', branch: 'althar/add-a-retry', newPullRequest: page, pushed, ahead: 1 },
    })
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({
        ...base,
        host: null,
        task: {
          ...base.task,
          phase: 'ready' as const,
          commits: 2,
          here: [
            repo('api', 'https://gitlab.acme.dev/web/api/-/merge_requests/new?x', true),
            repo('web', 'https://codeberg.org/me/web/compare/main...x', false),
          ],
        },
      })),
    })
    const open = vi.spyOn(window, 'open').mockReturnValue(null)
    withServices(<Task />, client)
    const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(outputs.getByText('2 commits not pushed')).toBeTruthy()
    expect(outputs.getByText('Not pushed yet')).toBeTruthy()
    expect(outputs.getByRole('button', { name: 'Push to origin' })).toBeTruthy()
    // The repository not on its remote yet: its page, once its branch went up, never before.
    await userEvent.click(outputs.getByRole('button', { name: 'Push and open on Codeberg' }))
    await waitFor(() => expect(open).toHaveBeenCalledWith('https://codeberg.org/me/web/compare/main...x', '_blank', THREAD_LINK_FEATURE))
    // Only that repository's branch: api's isn't published unasked.
    expect(client.pushBranch).toHaveBeenCalledExactlyOnceWith({ taskId: 't1', heads: [{ repository: 'web', head: 'web-head' }] })
    expect(vi.mocked(client.pushBranch).mock.invocationCallOrder[0]).toBeLessThan(open.mock.invocationCallOrder[0] ?? 0)
    open.mockRestore()
  })

  it('opens no page of its host’s where its branch didn’t go up', async () => {
    const base = thread({ session: null })
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({
        ...base,
        host: { product: 'gitlab' as const, name: 'GitLab', webUrl: 'https://gitlab.fnt.dev', connected: false },
        task: {
          ...base.task,
          phase: 'ready' as const,
          commits: 1,
          here: [
            {
              repository: 'engine',
              name: 'engine',
              branch: 'main',
              head: 'engine-head',
              remote: {
                name: 'origin',
                branch: 'althar/x',
                newPullRequest: 'https://gitlab.fnt.dev/fnt/engine/-/merge_requests/new',
                pushed: true,
                ahead: 1,
              },
            },
          ],
        },
      })),
      pushBranch: vi.fn(async () =>
        Promise.reject(new ApiError({ reason: 'PushRefused', message: 'origin/althar/x refused the push: protected branch.' })),
      ),
    })
    const open = vi.spyOn(window, 'open').mockReturnValue(null)
    withServices(<Task />, client)
    const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(outputs.getByText('Althar opens and follows its merge request once GitLab is connected.')).toBeTruthy()
    await userEvent.click(outputs.getByRole('button', { name: 'Push and open on GitLab' }))
    expect(await outputs.findByText('origin/althar/x refused the push: protected branch.')).toBeTruthy()
    expect(open).not.toHaveBeenCalled()
    open.mockRestore()
  })

  it('opens on its outputs once ready, switches faces by c and o, and goes back on Escape', async () => {
    const onBack = vi.fn()
    const file: ChangedFile = { path: 'src/checkout.ts', from: null, status: 'modified', add: 4, del: 1, binary: false, uncommitted: false }
    const here = [{ repository: 'kestrel', name: 'kestrel', branch: 'main', head: 'abc111' }]
    const base = thread({ session: null })
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({ ...base, task: { ...base.task, phase: 'ready' as const, files: [file], commits: 1, here } })),
    })
    withServices(<Task onBack={onBack} />, client)
    // What it made, on its branch: merged here, as the person says.
    const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(outputs.getByText('althar/add-a-retry')).toBeTruthy()
    expect(outputs.getByText('checkout.ts')).toBeTruthy()
    expect(screen.getByText('Ready to accept')).toBeTruthy()
    await userEvent.click(outputs.getByRole('button', { name: 'Merge into main on this Mac' }))
    await waitFor(() => expect(client.mergeHere).toHaveBeenCalledWith({ taskId: 't1', heads: [{ repository: 'kestrel', head: 'abc111' }] }))
    // c for the conversation, o for the outputs; not while typing.
    await userEvent.keyboard('c')
    expect(await screen.findByRole('region', { name: 'Thread' })).toBeTruthy()
    expect(screen.queryByRole('article', { name: 'Add a retry' })).toBeNull()
    await userEvent.type(screen.getByRole('textbox'), 'o')
    expect(screen.queryByRole('article', { name: 'Add a retry' })).toBeNull()
    ;(document.activeElement as HTMLElement | null)?.blur()
    await userEvent.keyboard('o')
    expect(await screen.findByRole('article', { name: 'Add a retry' })).toBeTruthy()
    await userEvent.keyboard('{Escape}')
    expect(onBack).toHaveBeenCalled()
  })

  it('says what merged here and whether its remote has it, and pushes it when the person says', async () => {
    const merged = [{ repository: 'kestrel', name: 'kestrel', branch: 'main', remote: 'origin/main', ahead: 1 }]
    const base = thread({ session: null })
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({ ...base, task: { ...base.task, phase: 'settled' as const, merged } })),
    })
    withServices(<Task />, client)
    const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(outputs.getByText('Into main on this Mac. origin doesn’t have it yet.')).toBeTruthy()
    expect(outputs.getByText('Merged')).toBeTruthy()
    await userEvent.click(outputs.getByRole('button', { name: 'Push main to origin' }))
    await waitFor(() => expect(client.pushHere).toHaveBeenCalledWith({ taskId: 't1' }))
    expect(outputs.queryByRole('button', { name: /^Merge into/ })).toBeNull()
  })

  it('offers the push of what merged here beside a pull request for the rest', async () => {
    const merged = [{ repository: 'web', name: 'web', branch: 'main', remote: 'origin/main', ahead: 2 }]
    const base = thread({ session: null })
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({ ...base, task: { ...base.task, phase: 'settled' as const, changes: [change()], merged } })),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Push main to origin' }))
    await waitFor(() => expect(client.pushHere).toHaveBeenCalledWith({ taskId: 't1' }))
  })

  it('says a merge here was pushed, or that there is nowhere to push it', async () => {
    const base = thread({ session: null })
    const once = (merged: ReadonlyArray<{ remote: string | null; ahead: number }>) =>
      fakeClient({
        getThread: vi.fn(async () => ({
          ...base,
          task: {
            ...base.task,
            phase: 'settled' as const,
            merged: merged.map((one) => ({ repository: 'kestrel', name: 'kestrel', branch: 'main', ...one })),
          },
        })),
      }).client
    const view = withServices(<Task />, once([{ remote: 'origin/main', ahead: 0 }]))
    // Nothing left to do there, it opens on its conversation, and what it made is a press away, in a line.
    await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
    expect(await screen.findByText('Merged into main, and pushed to origin.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Push/ })).toBeNull()
    view.unmount()
    withServices(<Task />, once([{ remote: null, ahead: 0 }]))
    await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
    expect(await screen.findByText('Merged into main on this Mac.')).toBeTruthy()
  })

  it('offers to have the lead settle a merge that conflicts, in words it acts on', async () => {
    const file: ChangedFile = { path: 'README.md', from: null, status: 'modified', add: 1, del: 1, binary: false, uncommitted: false }
    const here = [{ repository: 'kestrel', name: 'kestrel', branch: 'main', head: 'abc111' }]
    const base = thread({ session: null })
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({ ...base, task: { ...base.task, phase: 'ready' as const, files: [file], commits: 1, here } })),
    })
    vi.mocked(client.mergeHere).mockRejectedValueOnce(
      new ApiError({
        reason: 'CantMerge',
        message: 'It conflicts with the default branch, in README.md.',
        why: 'conflicts',
        detail: 'README.md',
      }),
    )
    withServices(<Task />, client)
    // A message half written meanwhile is the person's, and stays.
    await userEvent.click(await screen.findByRole('radio', { name: /Conversation/ }))
    await userEvent.type(await screen.findByRole('textbox', { name: /^Tell / }), 'And then')
    await userEvent.click(screen.getByRole('radio', { name: /Outputs/ }))
    const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
    await userEvent.click(outputs.getByRole('button', { name: 'Merge into main on this Mac' }))
    expect(await outputs.findByText(/It conflicts with main in README\.md\./)).toBeTruthy()
    await userEvent.click(outputs.getByRole('button', { name: 'Ask the lead to resolve it' }))
    await waitFor(() =>
      expect(client.send).toHaveBeenCalledWith(
        expect.objectContaining({
          body: expect.stringMatching(/^main has moved on, and merging this task's branch into it conflicts in README\.md\./),
        }),
      ),
    )
    expect(outputs.queryByRole('button', { name: 'Ask the lead to resolve it' })).toBeNull()
    await userEvent.click(screen.getByRole('radio', { name: /Conversation/ }))
    expect(await screen.findByRole('textbox', { name: /^Tell / })).toHaveProperty('value', 'And then')
  })

  it('opens a terminal in the repository whose own changes hold a merge here back, and offers it no more once the error is another’s', async () => {
    const file: ChangedFile = { path: 'engine/a.ts', from: null, status: 'modified', add: 1, del: 0, binary: false, uncommitted: false }
    const repo = (name: string) => ({
      repository: name,
      name,
      branch: 'main',
      head: `${name}-head`,
      remote: { name: 'origin', branch: 'althar/add-a-retry', newPullRequest: null, pushed: true, ahead: 1 },
    })
    const base = thread({ session: null })
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({
        ...base,
        host: null,
        task: { ...base.task, phase: 'ready' as const, files: [file], commits: 2, here: [repo('engine'), repo('frontend')] },
      })),
      pushBranch: vi.fn(async () =>
        Promise.reject(new ApiError({ reason: 'PushRefused', message: 'origin/althar/add-a-retry refused the push: protected branch.' })),
      ),
    })
    vi.mocked(client.mergeHere).mockRejectedValueOnce(
      new ApiError({
        reason: 'CantMerge',
        message: 'Your frontend’s main checkout has uncommitted changes to baseline.ts.',
        code: {
          _tag: 'CantMerge',
          why: 'busy',
          into: 'frontend’s main',
          files: ['baseline.ts'],
          detail: '/work/frontend-main',
          repository: 'frontend',
          checkedOut: 'main',
        },
      }),
    )
    withServices(<Task />, client)
    const outputs = within(await screen.findByRole('article', { name: 'Add a retry' }))
    await userEvent.click(outputs.getByRole('button', { name: /^Merge into main/ }))
    expect(await outputs.findByText(/uncommitted changes to baseline\.ts/)).toBeTruthy()
    // The second repository's checkout is in the way: the terminal opens there, not in the project's first.
    await userEvent.click(outputs.getByRole('button', { name: 'Open a terminal there' }))
    await waitFor(() =>
      expect(client.openTerminal).toHaveBeenCalledWith(
        expect.objectContaining({ taskId: null, repository: 'frontend', checkedOut: 'main' }),
      ),
    )
    // A push refused after it: that is the error now, with no terminal beside it.
    await userEvent.click(outputs.getByRole('button', { name: 'Push to origin' }))
    expect(await outputs.findByText('origin/althar/add-a-retry refused the push: protected branch.')).toBeTruthy()
    expect(outputs.queryByRole('button', { name: 'Open a terminal there' })).toBeNull()
  })

  it('says what merged in each of several repositories, pushes them all, and names the branch a conflict is with', async () => {
    const merged = [
      { repository: 'api', name: 'api', branch: 'main', remote: 'origin/main', ahead: 1 },
      { repository: 'web', name: 'web', branch: 'develop', remote: 'upstream/develop', ahead: 0 },
    ]
    const base = thread({ session: null })
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({ ...base, task: { ...base.task, phase: 'settled' as const, commits: 2, merged } })),
    })
    const view = withServices(<Task />, client)
    expect(await screen.findByText('Into main and develop on this Mac. origin and upstream don’t have it yet.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Push main to origin' }))
    await waitFor(() => expect(client.pushHere).toHaveBeenCalledWith({ taskId: 't1' }))
    view.unmount()
    // Ahead on both: one press pushes each.
    const both = fakeClient({
      getThread: vi.fn(async () => ({
        ...base,
        task: { ...base.task, phase: 'settled' as const, commits: 2, merged: merged.map((one) => ({ ...one, ahead: 1 })) },
      })),
    })
    const again = withServices(<Task />, both.client)
    expect(await screen.findByRole('button', { name: 'Push to each remote' })).toBeTruthy()
    again.unmount()
    // A conflict in one of several says whose branch it is with.
    const here = [
      { repository: 'api', name: 'api', branch: 'main', head: 'abc111' },
      { repository: 'web', name: 'web', branch: 'develop', head: 'def222' },
    ]
    const file: ChangedFile = { path: 'web/README.md', from: null, status: 'modified', add: 1, del: 1, binary: false, uncommitted: false }
    const conflicted = fakeClient({
      getThread: vi.fn(async () => ({ ...base, task: { ...base.task, phase: 'ready' as const, files: [file], commits: 1, here } })),
    })
    vi.mocked(conflicted.client.mergeHere).mockRejectedValueOnce(
      new ApiError({ reason: 'CantMerge', message: 'It conflicts.', why: 'conflicts', detail: 'web: README.md' }),
    )
    withServices(<Task />, conflicted.client)
    await userEvent.click(await screen.findByRole('button', { name: 'Merge into each default branch on this Mac' }))
    expect(await screen.findByText(/It conflicts with web’s develop in README\.md\./)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Ask the lead to resolve it' }))
    await waitFor(() =>
      expect(conflicted.client.send).toHaveBeenCalledWith(
        expect.objectContaining({ body: expect.stringMatching(/in web, develop conflicts in README\.md/) }),
      ),
    )
  })

  it('tells the lead of a task across repositories which default branch each conflicts with', () => {
    const here = [
      { name: 'api', branch: 'main' },
      { name: 'web', branch: 'develop' },
    ]
    expect(conflictsOf('web: README.md', here)).toEqual([{ name: 'web', branch: 'develop', files: 'README.md' }])
    expect(conflictsOf('api: a.ts; web: b.ts, c.ts', here).map((one) => [one.name, one.branch, one.files])).toEqual([
      ['api', 'main', 'a.ts'],
      ['web', 'develop', 'b.ts, c.ts'],
    ])
    expect(conflictsOf('README.md', [{ name: 'kestrel', branch: 'trunk' }])).toEqual([{ name: null, branch: 'trunk', files: 'README.md' }])
  })

  it('stays on the conversation the person is reading when the task becomes ready', async () => {
    const file: ChangedFile = { path: 'src/checkout.ts', from: null, status: 'modified', add: 4, del: 1, binary: false, uncommitted: false }
    const base = thread()
    const getThread = vi.fn(async () => ({ ...base, task: { ...base.task, files: [file] } }))
    const { client, emit } = fakeClient({ getThread })
    withServices(<Task />, client)
    expect(await screen.findByRole('region', { name: 'Thread' })).toBeTruthy()
    getThread.mockResolvedValue({ ...base, task: { ...base.task, files: [file], phase: 'ready' as const } })
    emit(changed('task', 't1', 'th1'))
    expect(await screen.findByText('Ready to accept')).toBeTruthy()
    expect(screen.getByRole('region', { name: 'Thread' })).toBeTruthy()
    expect(screen.queryByRole('article', { name: 'Add a retry' })).toBeNull()
  })

  it('accepts a ready pull request at the head it showed; what should change is said to its lead in the conversation', async () => {
    const base = thread()
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({
        ...base,
        task: { ...base.task, phase: 'ready' as const, changes: [change({ draft: false })], commits: 2 },
      })),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Accept and merge' }))
    await waitFor(() =>
      expect(client.merge).toHaveBeenCalledWith({ taskId: 't1', head: 'abc123', url: 'https://github.com/kestrel/api/pull/12' }),
    )
    expect(screen.queryByRole('button', { name: 'Ask for changes' })).toBeNull()
  })

  it('shows a pull request accepted into its merge queue as there, in its header and on its card, with nothing to accept', async () => {
    const base = thread()
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({
        ...base,
        task: { ...base.task, phase: 'ready' as const, changes: [change({ draft: false, queued: true })], commits: 2 },
      })),
    })
    withServices(<Task />, client)
    expect(await screen.findAllByText('In the merge queue')).toHaveLength(2)
    expect(screen.queryByText('Ready for you')).toBeNull()
    expect(screen.queryByRole('button', { name: 'Accept and merge' })).toBeNull()
  })

  it('counts what is left to push as soon as a push ends, its button busy until the card read since is shown', async () => {
    const base = thread()
    const url = 'https://github.com/kestrel/api/pull/12'
    const ready = (unpushed: number): ThreadSnapshot => ({
      ...base,
      task: { ...base.task, phase: 'ready' as const, changes: [change({ draft: false, localHead: 'def456', unpushed })], commits: 10 },
    })
    // Each read of the card after the push, answered when the test says; the store's of its items, at once.
    const rereads: Array<(snapshot: ThreadSnapshot) => void> = []
    const getThread = vi.fn<(read: { limit?: number }) => Promise<ThreadSnapshot>>(async () => ready(10))
    const { client, emit } = fakeClient({
      getThread,
      push: vi.fn(async () => {
        getThread.mockImplementation(({ limit }) =>
          limit === 0 ? new Promise<ThreadSnapshot>((resolve) => rereads.push(resolve)) : Promise.resolve(ready(0)),
        )
      }),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Push 10 commits' }))
    await waitFor(() => expect(client.push).toHaveBeenCalledWith({ taskId: 't1', head: 'def456', url }))
    const busy = () => screen.getByRole('button', { name: 'Push 10 commits' }).getAttribute('aria-busy')
    // The push's own read of the card, then another as the runtime's word of the push arrives, before the first answers.
    await waitFor(() => expect(rereads).toHaveLength(1))
    act(() => emit(changed('external_link', 'l1')))
    await waitFor(() => expect(rereads).toHaveLength(2))
    // The first answers, and the later read replaces it: Push stays under way, the ten never offered again as if nothing went.
    act(() => rereads[0]?.(ready(0)))
    await act(async () => {})
    expect(busy()).toBe('true')
    act(() => rereads[1]?.(ready(0)))
    // Read again, nothing is left: no second press.
    await waitFor(() => expect(screen.queryByRole('button', { name: /^Push \d+ commits?$/ })).toBeNull())
    expect(client.push).toHaveBeenCalledTimes(1)
  })

  it.each([false, true, null])('keeps a mid-turn send queued while the runtime accepts it (turnRunning=%s)', async (turnRunning) => {
    let accept: () => void = () => undefined
    const sent = new Promise<void>((resolve) => (accept = resolve))
    const { client } = fakeClient({
      getThread: vi.fn(async () => {
        const value = running()
        return {
          ...value,
          accepting: 'queued' as const,
          session: turnRunning === null ? null : { ...value.session!, accepting: 'queued' as const, turnRunning },
        }
      }),
      send: vi.fn(async () => sent),
    })
    withServices(<Task />, client)
    const box = await screen.findByRole('textbox')
    await userEvent.type(box, 'Then the changelog.{Enter}')
    await waitFor(() => expect(client.send).toHaveBeenCalled())
    const queue = screen.getByRole('region', { name: /queued/i })
    expect(within(queue).getByText('Then the changelog.')).toBeTruthy()
    expect(screen.getAllByText('Then the changelog.')).toHaveLength(1)
    await act(async () => accept())
  })

  it('draws a message whose turn is claimed but not started in the thread, not the queue', async () => {
    const base = thread()
    const queued = {
      ...items.you('Then the changelog.', { state: 'queued', interrupting: false }),
      sequence: (base.items.at(-1)?.sequence ?? 0) + 1,
    }
    // The runtime has claimed its turn but not begun reading it, which is what `accepting` says mid-turn.
    const claimed: ThreadSnapshot = {
      ...base,
      accepting: 'queued',
      session: base.session === null ? null : { ...base.session, turnRunning: false, accepting: 'queued' },
      items: [...base.items, queued],
    }
    const { client } = fakeClient({ getThread: vi.fn(async () => claimed) })
    withServices(<Task />, client)
    expect(await screen.findByText('Then the changelog.')).toBeTruthy()
    expect(screen.queryByRole('region', { name: /queued/i })).toBeNull()
    expect(screen.getAllByText('Then the changelog.')).toHaveLength(1)
  })

  it('draws a send while the agent starts in the thread, not the queue: nothing is ahead of it', async () => {
    const base = thread()
    const queued = {
      ...items.you('While it starts.', { state: 'queued', interrupting: false }),
      sequence: (base.items.at(-1)?.sequence ?? 0) + 1,
    }
    const starting: ThreadSnapshot = {
      ...base,
      accepting: 'now',
      session: base.session === null ? null : { ...base.session, state: 'starting', turnRunning: false, accepting: 'now' },
      items: [...base.items, queued],
    }
    const { client } = fakeClient({ getThread: vi.fn(async () => starting) })
    withServices(<Task />, client)
    expect(await screen.findByText('While it starts.')).toBeTruthy()
    expect(screen.queryByRole('region', { name: /queued/i })).toBeNull()
    expect(screen.getAllByText('While it starts.')).toHaveLength(1)
  })

  it('corrects a stale now-prediction into the queue without a second copy', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      const base = thread()
      const idle: ThreadSnapshot = {
        ...base,
        accepting: 'now',
        session: base.session === null ? null : { ...base.session, turnRunning: false, accepting: 'now' },
      }
      const stored = {
        ...items.you('Then the changelog.', { state: 'queued', interrupting: false }),
        sequence: (idle.items.at(-1)?.sequence ?? 0) + 1,
      }
      let head: ThreadSnapshot = idle
      const { client, emit } = fakeClient({ getThread: vi.fn(async () => head), send: vi.fn(async () => undefined) })
      withServices(<Task />, client)
      const box = await screen.findByRole('textbox')
      await userEvent.type(box, 'Then the changelog.{Enter}')
      await waitFor(() => expect(client.send).toHaveBeenCalled())
      expect(screen.queryByRole('region', { name: /queued/i })).toBeNull()
      expect(screen.getAllByText('Then the changelog.')).toHaveLength(1)
      const move = screen.getByText('Then the changelog.').closest('[data-move]')?.getAttribute('data-move')
      expect(move).toMatch(/^message:sending:/)
      // Queued after all: the workspace's thread has it, as the store reads it, and its head says the turn runs.
      head = {
        ...idle,
        items: [...idle.items, stored],
        accepting: 'queued',
        session: idle.session === null ? null : { ...idle.session, turnRunning: true, accepting: 'queued' },
      }
      act(() => {
        emit(changed('thread_item', stored.id))
        emit(changed('turn_delivery', 'd1'))
      })
      await act(async () => {
        await vi.advanceTimersByTimeAsync(80)
      })
      const queue = await screen.findByRole('region', { name: /queued/i })
      expect(within(queue).getByText('Then the changelog.')).toBeTruthy()
      expect(screen.getAllByText('Then the changelog.')).toHaveLength(1)
      expect(within(queue).getByText('Then the changelog.').closest('[data-move]')?.getAttribute('data-move')).toBe(move)
    } finally {
      vi.useRealTimers()
    }
  })

  it('corrects a stale queued-prediction into the thread without a second copy', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      const busy: ThreadSnapshot = running({ accepting: 'queued' })
      const stored = {
        ...items.you('Then the changelog.', { state: 'delivered', interrupting: false }),
        sequence: (busy.items.at(-1)?.sequence ?? 0) + 1,
      }
      let head: ThreadSnapshot = busy
      const { client, emit } = fakeClient({ getThread: vi.fn(async () => head), send: vi.fn(async () => undefined) })
      withServices(<Task />, client)
      const box = await screen.findByRole('textbox')
      await userEvent.type(box, 'Then the changelog.{Enter}')
      await waitFor(() => expect(client.send).toHaveBeenCalled())
      const queue = screen.getByRole('region', { name: /queued/i })
      expect(within(queue).getByText('Then the changelog.')).toBeTruthy()
      const move = within(queue).getByText('Then the changelog.').closest('[data-move]')?.getAttribute('data-move')
      expect(move).toMatch(/^message:sending:/)
      // Delivered after all: the workspace's thread has it, as the store reads it, and its head says the turn ended.
      head = {
        ...busy,
        items: [...busy.items, stored],
        accepting: 'now',
        session: busy.session === null ? null : { ...busy.session, turnRunning: false, accepting: 'now' },
      }
      act(() => {
        emit(changed('thread_item', stored.id))
        emit(changed('turn_delivery', 'd1'))
      })
      await act(async () => {
        await vi.advanceTimersByTimeAsync(80)
      })
      await waitFor(() => expect(screen.queryByRole('region', { name: /queued/i })).toBeNull())
      expect(screen.getAllByText('Then the changelog.')).toHaveLength(1)
      expect(screen.getByText('Then the changelog.').closest('[data-move]')?.getAttribute('data-move')).toBe(move)
    } finally {
      vi.useRealTimers()
    }
  })

  it('talks to its lead: sends, queues while it works, sends now, and interrupts', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    const view = withServices(<Task />, client)
    const box = await screen.findByRole('textbox', { name: 'Tell Claude Code something' })
    await userEvent.type(box, 'Add a test{Enter}')
    await waitFor(() => expect(client.send).toHaveBeenCalledWith({ threadId: 'th1', body: 'Add a test', disposition: 'after_current' }))
    expect((box as HTMLTextAreaElement).value).toBe('')

    vi.mocked(client.getThread).mockImplementation(async () => running())
    view.rerender(<></>)
    withServices(<Task />, client)
    const busy = await screen.findByRole('textbox', { name: 'Add to the queue, or interrupt the lead' })
    expect(screen.getByText('Working')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /Interrupt the lead/ }))
    expect(client.interrupt).toHaveBeenCalledWith({ threadId: 'th1' })
    await userEvent.type(busy, 'Stop, use the helper{Meta>}{Enter}{/Meta}')
    await waitFor(() =>
      expect(client.send).toHaveBeenCalledWith({ threadId: 'th1', body: 'Stop, use the helper', disposition: 'interrupt_and_continue' }),
    )
  })

  it('has what the person changed a goal to there again where that didn’t hold', async () => {
    const goal = nextGoal(null, { action: 'set', objective: 'Verify staging' })
    const now = { ...thread(), task: { ...thread().task, goal } }
    const setThreadGoal = vi.fn<Client['setThreadGoal']>(async () => {
      throw new ApiError({ reason: 'SqlError', message: 'Althar couldn’t record that.' })
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => now), setThreadGoal })
    withServices(<Task />, client)
    const line = within(await screen.findByRole('region', { name: 'Goal' }))
    await userEvent.click(line.getByRole('button', { expanded: false }))
    await userEvent.click(line.getByRole('button', { name: 'Edit' }))
    await userEvent.type(line.getByRole('textbox', { name: 'Objective' }), ' and production')
    await userEvent.click(line.getByRole('button', { name: 'Save' }))
    expect(await screen.findByText('Althar couldn’t record that.')).toBeTruthy()
    expect(line.getByRole('textbox', { name: 'Objective' })).toHaveProperty('value', 'Verify staging and production')
    await userEvent.click(line.getByRole('button', { name: 'Cancel' }))
    expect(line.getByText('Verify staging')).toBeTruthy()
  })

  it('keeps the goal visible across a stale read and routes its controls through the goal command', async () => {
    let now = thread()
    let accept: () => void = () => undefined
    const accepted = new Promise<void>((resolve) => (accept = resolve))
    const setThreadGoal = vi.fn<Client['setThreadGoal']>(async ({ control }) => {
      if (control.action === 'set') await accepted
      const goal = nextGoal(now.task.goal ?? null, control)
      now = { ...now, task: { ...now.task, goal } }
      return goal
    })
    const { client, emit } = fakeClient({ getThread: vi.fn(async () => now), setThreadGoal })
    withServices(<Task />, client)
    const composer = (await screen.findByRole('textbox', { name: 'Tell Claude Code something' })) as HTMLTextAreaElement
    await userEvent.type(composer, '/goal{Enter}')
    expect(composer.value).toBe('/goal ')
    expect(setThreadGoal).not.toHaveBeenCalled()
    await userEvent.type(composer, 'Verify staging{Enter}')
    let goal = within(screen.getByRole('region', { name: 'Goal' }))
    expect(goal.getByRole('status').textContent).toBe('Active')
    expect(setThreadGoal).toHaveBeenLastCalledWith({ threadId: 'th1', control: { action: 'set', objective: 'Verify staging' } })

    // Its head read again, as the task moved, says no goal yet: the one set shows all the same.
    const reads = headReads(client)
    act(() => emit(changed('task', now.task.id)))
    await waitFor(() => expect(headReads(client)).toBe(reads + 1))
    expect(goal.getByRole('status').textContent).toBe('Active')
    await act(async () => accept())

    // /goal opens into the goal itself on the composer's edge, its own line stepping aside meanwhile; Enter does its first.
    await userEvent.type(composer, '/goal{Enter}')
    expect(composer.value).toBe('/goal ')
    expect(screen.queryByRole('region', { name: 'Goal' })).toBeNull()
    const commands = within(screen.getByRole('listbox', { name: 'Commands' }))
    expect(commands.getAllByRole('option').map((row) => row.textContent)).toEqual([
      'pauseStop working toward it for now',
      'editChange the objective',
      'clearRemove the goal',
    ])
    expect(screen.getByText('Active · 0 of 12 turns')).toBeTruthy()
    await userEvent.keyboard('{Enter}')
    expect(composer.value).toBe('')
    expect(setThreadGoal).toHaveBeenLastCalledWith({ threadId: 'th1', control: { action: 'pause' } })
    goal = within(screen.getByRole('region', { name: 'Goal' }))
    expect(goal.getByRole('status').textContent).toBe('Paused')
    await userEvent.click(goal.getByRole('button', { name: 'Resume' }))
    expect(goal.getByRole('status').textContent).toBe('Active')
    await userEvent.click(goal.getByRole('button', { name: 'Pause' }))
    expect(goal.getByRole('status').textContent).toBe('Paused')
    await userEvent.click(goal.getByRole('button', { expanded: false }))
    await userEvent.click(goal.getByRole('button', { name: 'Edit' }))
    const objective = goal.getByRole('textbox', { name: 'Objective' })
    await userEvent.clear(objective)
    expect(goal.getByRole('button', { name: 'Save' })).toHaveProperty('disabled', true)
    await userEvent.type(objective, 'Verify staging and production')
    await userEvent.click(goal.getByRole('button', { name: 'Save' }))
    expect(goal.getByText('Verify staging and production')).toBeTruthy()
    expect(setThreadGoal).toHaveBeenLastCalledWith({
      threadId: 'th1',
      control: { action: 'edit', objective: 'Verify staging and production' },
    })
    await userEvent.click(goal.getByRole('button', { name: 'Resume' }))
    expect(goal.getByRole('status').textContent).toBe('Active')
    await userEvent.click(goal.getByRole('button', { name: 'Clear' }))
    expect(screen.queryByRole('region', { name: 'Goal' })).toBeNull()
    expect(client.send).not.toHaveBeenCalled()
  })

  it('offers a goal’s controls where its home takes goals from a window on another computer', async () => {
    // Over SSH as its operator: its home lists every call a socket may make, a goal among them, and says what it has.
    let now = thread({ task: { ...thread().task, goal: nextGoal(null, { action: 'set', objective: 'Verify staging' }, 'person') } })
    const setThreadGoal = vi.fn<Client['setThreadGoal']>(async ({ control }) => {
      const goal = nextGoal(now.task.goal ?? null, control, 'anotherConnection')
      now = { ...now, task: { ...now.task, goal } }
      return goal
    })
    const { client } = fakeClient({
      getThread: vi.fn(async () => now),
      setThreadGoal,
      connection: remoteConnection(socketCallsOf(true), API_CALLS),
    })
    withServices(<Task />, client)
    const shown = within(await screen.findByRole('region', { name: 'Goal' }))
    expect(shown.queryByText('Set from another connection')).toBeNull()
    // Paused from here, it goes on as another connection's, as its home keeps it, and says so at once.
    await userEvent.click(shown.getByRole('button', { name: 'Pause' }))
    expect(shown.getByRole('status').textContent).toBe('Paused')
    expect(shown.getByText('Set from another connection')).toBeTruthy()
    expect(setThreadGoal).toHaveBeenLastCalledWith({ threadId: 'th1', control: { action: 'pause' } })
    const composer = (await screen.findByRole('textbox', { name: 'Tell Claude Code something' })) as HTMLTextAreaElement
    await userEvent.type(composer, '/goal resume{Enter}')
    await waitFor(() => expect(setThreadGoal).toHaveBeenLastCalledWith(expect.objectContaining({ control: { action: 'resume' } })))
    expect(screen.queryByText('Set goals from Althar’s window on the workspace itself.')).toBeNull()
    expect(client.send).not.toHaveBeenCalled()
  })

  it('says a goal was set from another connection beside it, and nothing more once the person changes it', async () => {
    const set = nextGoal(null, { action: 'set', objective: 'Verify staging' }, 'anotherConnection')
    let now = thread({ task: { ...thread().task, goal: set } })
    let accept: () => void = () => undefined
    const accepted = new Promise<void>((resolve) => (accept = resolve))
    const setThreadGoal = vi.fn<Client['setThreadGoal']>(async ({ control }) => {
      if (control.action === 'edit') await accepted
      const goal = nextGoal(now.task.goal ?? null, control, 'person')
      now = { ...now, task: { ...now.task, goal } }
      return goal
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => now), setThreadGoal })
    withServices(<Task />, client)
    const shown = within(await screen.findByRole('region', { name: 'Goal' }))
    expect(shown.getByText('Set from another connection')).toBeTruthy()
    // The person's own pause leaves it another connection's.
    await userEvent.click(shown.getByRole('button', { name: 'Pause' }))
    expect(shown.getByRole('status').textContent).toBe('Paused')
    expect(shown.getByText('Set from another connection')).toBeTruthy()
    // Their own objective makes it theirs, at once, before the runtime answers.
    await userEvent.click(shown.getByRole('button', { expanded: false }))
    await userEvent.click(shown.getByRole('button', { name: 'Edit' }))
    const objective = shown.getByRole('textbox', { name: 'Objective' })
    await userEvent.clear(objective)
    await userEvent.type(objective, 'Verify staging and production')
    await userEvent.click(shown.getByRole('button', { name: 'Save' }))
    expect(shown.queryByText('Set from another connection')).toBeNull()
    await act(async () => accept())
    await waitFor(() => expect(now.task.goal?.objective).toBe('Verify staging and production'))
    expect(shown.queryByText('Set from another connection')).toBeNull()
  })

  it('says nothing of who set a goal where its home says none, as one of an older release', async () => {
    const goal = nextGoal(null, { action: 'set', objective: 'Verify staging' })
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ task: { ...thread().task, goal } })) })
    withServices(<Task />, client)
    const shown = within(await screen.findByRole('region', { name: 'Goal' }))
    expect(goal?.setBy).toBeUndefined()
    expect(shown.getByRole('status').textContent).toBe('Active')
    expect(shown.queryByText('Set from another connection')).toBeNull()
  })

  it('offers no goal where its home is too old to take one from this window, shows the one there is, and says where they’re set', async () => {
    // A window on another computer, over SSH as its operator, on a released workspace, as v0.11.0: it lists a goal among the
    // calls a socket may make, as its contract marked it, yet refuses it, and says no `has`.
    const goal = nextGoal(null, { action: 'set', objective: 'Verify staging' })
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...thread().task, goal } })),
      setThreadGoal: vi.fn<Client['setThreadGoal']>(async () => goal),
      connection: remoteConnection(socketCallsOf(true)),
    })
    withServices(<Task />, client)
    const composer = (await screen.findByRole('textbox', { name: 'Tell Claude Code something' })) as HTMLTextAreaElement
    // The goal is there to read, with nothing to change it by.
    const shown = within(await screen.findByRole('region', { name: 'Goal' }))
    expect(shown.getByRole('status').textContent).toBe('Active')
    await userEvent.click(shown.getByRole('button', { expanded: false }))
    expect(shown.getByText('0 of 12 automatic turns used')).toBeTruthy()
    for (const name of ['Pause', 'Resume', 'Edit', 'Clear']) expect(shown.queryByRole('button', { name })).toBeNull()
    // A slash offers no /goal; one typed whole stays in the composer, with where goals are set.
    await userEvent.type(composer, '/')
    expect(within(screen.getByRole('listbox', { name: 'Commands' })).queryByRole('option', { name: /^goal/ })).toBeNull()
    await userEvent.type(composer, 'goal pause{Enter}')
    expect(await screen.findByText('Set goals from Althar’s window on the workspace itself.')).toBeTruthy()
    expect(composer.value).toBe('/goal pause')
    expect(client.setThreadGoal).not.toHaveBeenCalled()
    expect(client.send).not.toHaveBeenCalled()
  })

  it('keeps a goal draft and its chosen lead when Althar rejects it, and preserves attachments alongside it', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread()),
      setThreadGoal: vi
        .fn<Client['setThreadGoal']>()
        .mockRejectedValueOnce(new ApiError({ reason: 'Invalid', message: 'Enter a shorter goal.' })),
    })
    withServices(<Task />, client)
    const composer = (await screen.findByRole('textbox', { name: 'Tell Claude Code something' })) as HTMLTextAreaElement
    await userEvent.click(screen.getByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(await screen.findByRole('radio', { name: /gpt-5\.2-codex/ }))
    await userEvent.keyboard('{Escape}')
    await userEvent.type(composer, '/goal Verify the fix{Enter}')
    expect(await screen.findByText('Enter a shorter goal.')).toBeTruthy()
    expect(composer.value).toBe('/goal Verify the fix')
    expect(screen.queryByRole('region', { name: 'Goal' })).toBeNull()
    expect(screen.getByText(/gpt-5\.2-codex takes over from Claude Opus when you send\./)).toBeTruthy()
    expect(client.setThreadGoal).toHaveBeenCalledWith({
      threadId: 'th1',
      control: { action: 'set', objective: 'Verify the fix' },
      lead: expect.objectContaining({ agentId: 'codex', model: 'gpt-5.2-codex' }),
    })

    await userEvent.click(screen.getByRole('button', { name: 'Keep Claude Opus' }))
    fireEvent.drop(composer, { dataTransfer: { types: ['Files'], files: [new File([PNG], 'shot.png', { type: 'image/png' })] } })
    expect(await screen.findByRole('img', { name: 'shot.png' })).toBeTruthy()
    await userEvent.click(composer)
    await userEvent.keyboard('{Enter}')
    expect(await screen.findByText('Send attachments in a message alongside the goal.')).toBeTruthy()
    expect(composer.value).toBe('/goal Verify the fix')
    expect(screen.getByRole('img', { name: 'shot.png' })).toBeTruthy()
    expect(client.setThreadGoal).toHaveBeenCalledTimes(1)
    expect(client.send).not.toHaveBeenCalled()
  })

  it('sends images dropped on its composer with what the person says, and shows them in the thread at once', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    withServices(<Task />, client)
    const box = await screen.findByRole('textbox', { name: 'Tell Claude Code something' })
    fireEvent.drop(box, { dataTransfer: { types: ['Files'], files: [new File([PNG], 'shot.png', { type: 'image/png' })] } })
    expect(await screen.findByRole('img', { name: 'shot.png' })).toBeTruthy()
    await userEvent.type(box, 'Look at this{Enter}')
    await waitFor(() =>
      expect(client.send).toHaveBeenCalledWith({
        threadId: 'th1',
        body: 'Look at this',
        disposition: 'after_current',
        images: [{ data: Buffer.from(PNG).toString('base64'), name: 'shot.png' }],
      }),
    )
    // Out of the composer, and on the message in the thread, drawn from its own bytes.
    expect(screen.queryByRole('list', { name: /to send/ })).toBeNull()
    expect(screen.getByRole('button', { name: 'View shot.png' })).toBeTruthy()
    // Words sent on their own go as before.
    await userEvent.type(box, 'And this{Enter}')
    await waitFor(() => expect(client.send).toHaveBeenLastCalledWith({ threadId: 'th1', body: 'And this', disposition: 'after_current' }))
  })

  it('sends a PDF and a folder dropped on its composer as files: chips in the tray, granted by main, and on the message at once', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    const host = fakeHost()
    withServices(<Task />, client, host)
    const box = await screen.findByRole('textbox', { name: 'Tell Claude Code something' })
    const pdf = new File(['%PDF-1.7 the spec'], 'refund-spec.pdf', { type: 'application/pdf' })
    // A folder, as a drop hands it: no kind, no size of its own.
    const folder = new File([], 'fixtures')
    fireEvent.drop(box, { dataTransfer: { types: ['Files'], files: [pdf, folder] } })
    const tray = await screen.findByRole('list', { name: '2 attachments to send' })
    await waitFor(() => expect(within(tray).getByText('3 files · 0 B')).toBeTruthy())
    expect(within(tray).getByText('17 B')).toBeTruthy()
    expect(host.attach).toHaveBeenCalledWith(pdf)
    expect(host.attach).toHaveBeenCalledWith(folder)
    await userEvent.type(box, 'Read these{Enter}')
    await waitFor(() =>
      expect(client.send).toHaveBeenCalledWith({
        threadId: 'th1',
        body: 'Read these',
        disposition: 'after_current',
        files: [{ grant: 'grant_refund-spec.pdf' }, { grant: 'grant_fixtures' }],
      }),
    )
    // Out of the composer, and on the message in the thread, a chip each.
    expect(screen.queryByRole('list', { name: /to send/ })).toBeNull()
    expect(screen.getByText('refund-spec.pdf')).toBeTruthy()
    expect(screen.getByText('fixtures')).toBeTruthy()
  })

  it('refuses a folder too large to send in a line over the field, and keeps the rest', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    const host = fakeHost({
      attach: vi.fn(async (file: File) =>
        file.name === 'Downloads'
          ? { ok: false as const, name: 'Downloads', why: 'too_large' as const }
          : { ok: true as const, grant: 'grant_log', name: file.name, kind: 'file' as const, bytes: 2048, entries: null },
      ),
    })
    withServices(<Task />, client, host)
    const box = await screen.findByRole('textbox', { name: 'Tell Claude Code something' })
    fireEvent.drop(box, { dataTransfer: { types: ['Files'], files: [new File([], 'Downloads'), new File(['x'], 'run.log')] } })
    expect(await screen.findByText('Downloads is larger than 50 MB, so it can’t be sent.')).toBeTruthy()
    expect(await screen.findByRole('list', { name: '1 attachment to send' })).toBeTruthy()
    expect(screen.getByText('2 KB')).toBeTruthy()
  })

  it('puts a message Althar didn’t take back in the composer, its words and its images, to send again', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    vi.mocked(client.send).mockRejectedValueOnce(
      new ApiError({ reason: 'ImageRefused', message: 'Althar has nowhere to keep images here.' }),
    )
    withServices(<Task />, client)
    const box = await screen.findByRole('textbox', { name: 'Tell Claude Code something' })
    fireEvent.drop(box, { dataTransfer: { types: ['Files'], files: [new File([PNG], 'shot.png', { type: 'image/png' })] } })
    expect(await screen.findByRole('img', { name: 'shot.png' })).toBeTruthy()
    await userEvent.type(box, 'Look at this{Enter}')
    expect(await screen.findByRole('alert')).toBeTruthy()
    await waitFor(() => expect((box as HTMLTextAreaElement).value).toBe('Look at this'))
    expect(screen.getByRole('list', { name: '1 attachment to send' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'View shot.png' })).toBeNull()
    // Sent again, it goes as it was.
    await userEvent.type(box, '{Enter}')
    await waitFor(() =>
      expect(client.send).toHaveBeenLastCalledWith({
        threadId: 'th1',
        body: 'Look at this',
        disposition: 'after_current',
        images: [{ data: Buffer.from(PNG).toString('base64'), name: 'shot.png' }],
      }),
    )
  })

  it('keeps a message Althar queued where it is when the lead it starts or resumes doesn’t, so it is never sent twice', async () => {
    const base = snapshot()
    const stopped = (actions: ThreadSnapshot['task']['actions']) =>
      thread({ task: { ...base.task, lead: { agentId: 'claude-code', model: 'claude-opus-5', account: null }, actions }, session: null })
    for (const [actions, starting] of [
      [[], 'startSession'],
      [['resume'], 'resumeTask'],
    ] as const) {
      const { client } = fakeClient({ getThread: vi.fn(async () => stopped([...actions])) })
      vi.mocked(client[starting]).mockRejectedValueOnce(new ApiError({ reason: 'SessionFailed', message: "Claude Code couldn't start." }))
      const view = withServices(<Task />, client)
      await waitFor(() => expect(client.status).toHaveBeenCalled())
      const box = await screen.findByRole('textbox', { name: /^Tell .* something$/ })
      fireEvent.drop(box, { dataTransfer: { types: ['Files'], files: [new File([PNG], 'shot.png', { type: 'image/png' })] } })
      expect(await screen.findByRole('img', { name: 'shot.png' })).toBeTruthy()
      await userEvent.type(box, 'Carry on{Enter}')
      expect(await screen.findByText("Claude Code couldn't start.")).toBeTruthy()
      expect(client[starting]).toHaveBeenCalled()
      // Queued, it stays in the thread, and the composer stays empty: nothing to send again.
      expect(screen.getByText('Carry on', { selector: 'p' })).toBeTruthy()
      expect((box as HTMLTextAreaElement).value).toBe('')
      expect(screen.queryByRole('list', { name: /to send/ })).toBeNull()
      await userEvent.type(box, '{Enter}')
      expect(client.send).toHaveBeenCalledTimes(1)
      view.unmount()
    }
  })

  it('keeps the agent picked to take over, and what was said, when the handover doesn’t go', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    vi.mocked(client.switchAgent).mockRejectedValueOnce(new Error('Althar is restarting.'))
    withServices(<Task />, client)
    const box = await screen.findByRole('textbox', { name: 'Tell Claude Code something' })
    await userEvent.click(screen.getByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(await screen.findByRole('radio', { name: /gpt-5\.2-codex/ }))
    await userEvent.keyboard('{Escape}')
    await userEvent.type(box, 'Over to you{Enter}')
    expect(await screen.findByRole('alert')).toBeTruthy()
    await waitFor(() => expect((box as HTMLTextAreaElement).value).toBe('Over to you'))
    expect(screen.getByText(/gpt-5\.2-codex takes over from Claude Opus when you send\./)).toBeTruthy()
  })

  it('keeps the agent taking over in the picker while its switch is on its way, moves a pick made then to it, and asks for the switch once', async () => {
    const base = thread()
    let landed = false
    // Once the runtime has the switch, the thread says Codex takes over, as the runtime does the moment the lead going out lets go.
    const taking = (): ThreadSnapshot => ({
      ...base,
      session:
        base.session === null
          ? null
          : { ...base.session, held: false, handover: true, nextLead: { agentId: 'codex', model: 'gpt-5.2-codex', effort: null } },
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => (landed ? taking() : base)) })
    let release: () => void = () => {}
    vi.mocked(client.switchAgent).mockImplementationOnce(() => new Promise<string>((resolve) => (release = () => resolve('s2'))))
    withServices(<Task />, client)
    const box = await screen.findByRole('textbox', { name: 'Tell Claude Code something' })
    await userEvent.click(screen.getByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(await screen.findByRole('radio', { name: /gpt-5\.2-codex/ }))
    await userEvent.keyboard('{Escape}')
    await userEvent.type(box, 'Over to you{Enter}')
    await waitFor(() => expect(client.switchAgent).toHaveBeenCalledTimes(1))
    // The switch is open: the picker is on the agent taking over, not the one going out, and a pick on it is for it.
    const lead = await screen.findByRole('button', { name: /^Lead: gpt-5\.2-codex/ })
    await userEvent.click(lead)
    await userEvent.click(await screen.findByRole('radio', { name: 'Extra high' }))
    await userEvent.keyboard('{Escape}')
    expect(await screen.findByRole('button', { name: 'Lead: gpt-5.2-codex Extra high' })).toBeTruthy()
    // Said again meanwhile, it is not another switch.
    await userEvent.type(box, 'And this{Enter}')
    expect(client.switchAgent).toHaveBeenCalledTimes(1)
    expect(client.setEffort).not.toHaveBeenCalled()
    landed = true
    release()
    await waitFor(() => expect(client.setEffort).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'codex', effort: 'extra-high' }))
    expect(client.switchAgent).toHaveBeenCalledTimes(1)
  })

  it('leaves a queued message in the queue when its images wouldn’t fit beside those waiting', async () => {
    const picture = (n: number) => ({
      digest: n.toString(16).padStart(64, '0'),
      mediaType: 'image/png',
      bytes: 68,
      width: 1,
      height: 1,
      name: `${n}.png`,
      unkept: null,
    })
    const queued = items.you(
      'All of these',
      { state: 'queued', interrupting: false },
      [],
      Array.from({ length: 10 }, (_, n) => picture(n)),
    )
    const { client } = fakeClient({ getThread: vi.fn(async () => running({ items: [items.you('Add a retry'), queued] })) })
    withServices(<Task />, client)
    const busy = await screen.findByRole('textbox', { name: 'Add to the queue, or interrupt the lead' })
    fireEvent.drop(busy, { dataTransfer: { types: ['Files'], files: [new File([PNG], 'shot.png', { type: 'image/png' })] } })
    expect(await screen.findByRole('img', { name: 'shot.png' })).toBeTruthy()
    await userEvent.click(await screen.findByRole('button', { name: 'Edit' }))
    expect(
      await screen.findByText('Its images don’t fit beside these: a message can carry at most 10 images. Remove some first.'),
    ).toBeTruthy()
    expect(client.takeBack).not.toHaveBeenCalled()
    expect(screen.getByRole('region', { name: 'Queued' })).toBeTruthy()
    expect(screen.getByRole('list', { name: '1 attachment to send' })).toBeTruthy()
  })

  it('takes no images for a lead that doesn’t take them, and holds back those added before another was picked', async () => {
    const base = thread()
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({
        ...base,
        session: base.session === null ? null : { ...base.session, agentId: 'codex', agentName: 'Codex' },
      })),
    })
    // A picture with no file behind it, as a pasted one: it can't go as a file either.
    const view = withServices(<Task />, client, fakeHost({ attach: vi.fn(async () => null) }))
    const box = await screen.findByRole('textbox', { name: 'Tell Codex something' })
    await waitFor(() => expect(client.getModels).toHaveBeenCalled())
    fireEvent.drop(box, { dataTransfer: { types: ['Files'], files: [new File([PNG], 'shot.png', { type: 'image/png' })] } })
    expect(await screen.findByText('Codex doesn’t take images.')).toBeTruthy()
    expect(screen.queryByRole('img', { name: 'shot.png' })).toBeNull()
    // One with a file behind it goes to it as a file, which it opens by its path.
    view.unmount()
    withServices(<Task />, client)
    const again = await screen.findByRole('textbox', { name: 'Tell Codex something' })
    await waitFor(() => expect(client.getModels).toHaveBeenCalled())
    fireEvent.drop(again, { dataTransfer: { types: ['Files'], files: [new File([PNG], 'shot.png', { type: 'image/png' })] } })
    expect(await within(await screen.findByRole('list', { name: '1 attachment to send' })).findByText('shot.png')).toBeTruthy()
    expect(screen.queryByRole('img', { name: 'shot.png' })).toBeNull()
  })

  it('holds a message back, saying why, when the agent picked to take over doesn’t take images', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    withServices(<Task />, client)
    const box = await screen.findByRole('textbox', { name: 'Tell Claude Code something' })
    fireEvent.drop(box, { dataTransfer: { types: ['Files'], files: [new File([PNG], 'shot.png', { type: 'image/png' })] } })
    expect(await screen.findByRole('img', { name: 'shot.png' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(await screen.findByRole('radio', { name: /gpt-5\.2-codex/ }))
    await userEvent.keyboard('{Escape}')
    expect(await screen.findByText('Codex doesn’t take images. Remove them to send this, or pick an agent that does.')).toBeTruthy()
    await userEvent.type(box, 'Over to you{Enter}')
    expect(client.switchAgent).not.toHaveBeenCalled()
    expect((box as HTMLTextAreaElement).value).toBe('Over to you')
    // Taken off, the message goes.
    await userEvent.click(screen.getByRole('button', { name: 'Remove shot.png' }))
    await userEvent.type(box, '{Enter}')
    await waitFor(() =>
      expect(client.switchAgent).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'codex', model: 'gpt-5.2-codex', body: 'Over to you' }),
    )
  })

  it('drops another agent picked to take over once the lead it was to take over from stops', async () => {
    const base = thread()
    let current = base
    const { client, emit } = fakeClient({ getThread: vi.fn(async () => current) })
    withServices(<Task />, client)
    await screen.findByRole('textbox', { name: 'Tell Claude Code something' })
    await userEvent.click(screen.getByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(await screen.findByRole('radio', { name: /gpt-5\.2-codex/ }))
    await userEvent.keyboard('{Escape}')
    await screen.findByRole('textbox', { name: 'Tell Codex something' })
    // The lead stops before the person says anything; later a lead is on it again, on Claude Code, as it was.
    const lead = { agentId: 'claude-code', model: 'opus', account: null }
    current = { ...base, session: null, task: { ...base.task, phase: 'stopped', actions: ['resume', 'abandon'], lead } }
    act(() => emit(changed('provider_session', 's1')))
    await screen.findByText('Stopped')
    current = base
    act(() => emit(changed('provider_session', 's1')))
    // What the person says goes to it: Codex taking over was for the lead that stopped.
    await userEvent.type(await screen.findByRole('textbox', { name: 'Tell Claude Code something' }), 'Go on{Enter}')
    await waitFor(() => expect(client.send).toHaveBeenCalledWith({ threadId: 'th1', body: 'Go on', disposition: 'after_current' }))
    expect(client.switchAgent).not.toHaveBeenCalled()
  })

  it('puts a queued message back in the composer with its images, which go again by their digests', async () => {
    const picture = { digest: 'f'.repeat(64), mediaType: 'image/png', bytes: 68, width: 1, height: 1, name: 'shot.png', unkept: null }
    const queued = items.you('Like this', { state: 'queued', interrupting: false }, [], [picture])
    const { client } = fakeClient({ getThread: vi.fn(async () => running({ items: [items.you('Add a retry'), queued] })) })
    withServices(<Task />, client)
    const busy = await screen.findByRole('textbox', { name: 'Add to the queue, or interrupt the lead' })
    // The queue says what went with it.
    expect(screen.getByText(/1 image$/)).toBeTruthy()
    await userEvent.click(await screen.findByRole('button', { name: 'Edit' }))
    expect(await screen.findByRole('img', { name: 'shot.png' })).toHaveProperty('src', `althar-picture://shot/${'f'.repeat(64)}?w=1120`)
    await userEvent.type(busy, ' too{Enter}')
    await waitFor(() =>
      expect(client.send).toHaveBeenCalledWith({
        threadId: 'th1',
        body: 'Like this too',
        disposition: 'after_current',
        images: [{ digest: 'f'.repeat(64), name: 'shot.png' }],
      }),
    )
  })

  it('names its lead by model, with the agent and account it runs on said on hover, and switches a model off from every model', async () => {
    const base = thread()
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({ ...base, session: base.session === null ? null : { ...base.session, account: 'work' } })),
      getModels: vi.fn(async () => models.map((offered) => (offered.agentId === 'codex' ? { ...offered, blocked: ['gpt-5.2'] } : offered))),
    })
    withServices(<Task />, client)
    expect((await screen.findAllByText(', via Claude Code · work')).length).toBeGreaterThan(0)
    await userEvent.click(await screen.findByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(screen.getByRole('button', { name: /All models/ }))
    const browser = await screen.findByRole('dialog')
    // Switched off: there, and not to be chosen, until it is switched on again.
    expect(within(browser).getByRole('button', { name: 'Use gpt-5.2' })).toHaveProperty('disabled', true)
    await userEvent.click(within(browser).getByRole('button', { name: 'Don’t use gpt-5.2' }))
    expect(client.setModelBlocked).toHaveBeenCalledWith({ agentId: 'codex', model: 'gpt-5.2', blocked: false })
    await userEvent.click(within(browser).getByRole('button', { name: 'Don’t use Claude Sonnet' }))
    expect(client.setModelBlocked).toHaveBeenLastCalledWith({ agentId: 'claude-code', model: 'sonnet', blocked: true })
  })

  it('shows what the person sends at once, before Althar has it, and takes it out of the thread again if the send fails', async () => {
    let answer: () => void = () => undefined
    let refuse: (failure: Error) => void = () => undefined
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    vi.mocked(client.send).mockImplementationOnce(() => new Promise<void>((resolve) => (answer = resolve)))
    withServices(<Task />, client)
    const box = await screen.findByRole('textbox', { name: 'Tell Claude Code something' })
    await userEvent.type(box, 'Add a test{Enter}')
    // In the thread while the send is still on its way.
    expect(screen.getByText('Add a test')).toBeTruthy()
    answer()
    vi.mocked(client.send).mockImplementationOnce(() => new Promise<void>((_, reject) => (refuse = reject)))
    await userEvent.type(box, 'Never mind{Enter}')
    expect(screen.getByText('Never mind')).toBeTruthy()
    refuse(new Error('Althar is restarting.'))
    await waitFor(() => expect(screen.queryByText('Never mind', { selector: 'p' })).toBeNull())
    expect(await screen.findByRole('alert')).toBeTruthy()
    // Back in the composer, to send again.
    expect((box as HTMLTextAreaElement).value).toBe('Never mind')
  })

  it('takes back a queued message, or puts it back in the composer to change', async () => {
    const edited = items.you('Use the helper', { state: 'queued', interrupting: false })
    const dropped = items.you('Skip the docs', { state: 'queued', interrupting: false })
    const { client } = fakeClient({ getThread: vi.fn(async () => running({ items: [items.you('Add a retry'), edited, dropped] })) })
    withServices(<Task />, client)
    const busy = await screen.findByRole('textbox', { name: 'Add to the queue, or interrupt the lead' })
    expect(screen.getByRole('region', { name: '2 queued' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Take “Skip the docs” out of the queue' }))
    expect(client.takeBack).toHaveBeenCalledWith({ itemId: dropped.id })
    await userEvent.click(await screen.findByRole('button', { name: 'Edit' }))
    expect(client.takeBack).toHaveBeenCalledWith({ itemId: edited.id })
    await waitFor(() => expect((busy as HTMLTextAreaElement).value).toBe('Use the helper'))
    expect(screen.queryByRole('region', { name: /queued/ })).toBeNull()
    expect(screen.queryByText('Skip the docs')).toBeNull()
  })

  it('leaves a queued message where it is, and the composer as it was, when the lead has it already', async () => {
    const queued = items.you('Use the helper', { state: 'queued', interrupting: false })
    const { client } = fakeClient({ getThread: vi.fn(async () => running({ items: [items.you('Add a retry'), queued] })) })
    vi.mocked(client.takeBack).mockRejectedValueOnce(new Error('The lead has read it already.'))
    withServices(<Task />, client)
    const busy = await screen.findByRole('textbox', { name: 'Add to the queue, or interrupt the lead' })
    await userEvent.click(await screen.findByRole('button', { name: 'Edit' }))
    expect(await screen.findByRole('alert')).toBeTruthy()
    expect((busy as HTMLTextAreaElement).value).toBe('')
    expect(screen.getByRole('region', { name: 'Queued' })).toBeTruthy()
  })

  it('takes its images off again with its words, leaving the draft as it was, when the lead has the message already', async () => {
    const picture = { digest: 'e'.repeat(64), mediaType: 'image/png', bytes: 68, width: 1, height: 1, name: 'queued.png', unkept: null }
    const queued = items.you('Like this', { state: 'queued', interrupting: false }, [], [picture])
    const { client } = fakeClient({ getThread: vi.fn(async () => running({ items: [items.you('Add a retry'), queued] })) })
    let refuse: (failure: Error) => void = () => undefined
    vi.mocked(client.takeBack).mockImplementationOnce(() => new Promise<never>((_, reject) => (refuse = reject)))
    withServices(<Task />, client)
    const busy = await screen.findByRole('textbox', { name: 'Add to the queue, or interrupt the lead' })
    await userEvent.type(busy, 'My own words')
    fireEvent.drop(busy, { dataTransfer: { types: ['Files'], files: [new File([PNG], 'mine.png', { type: 'image/png' })] } })
    expect(await screen.findByRole('img', { name: 'mine.png' })).toBeTruthy()
    await userEvent.click(await screen.findByRole('button', { name: 'Edit' }))
    // In the composer at once, its image beside the one there was.
    expect(await screen.findByRole('img', { name: 'queued.png' })).toBeTruthy()
    // The lead had it already: the words and the image it brought go, what was there before stays.
    await act(async () => refuse(new Error('The lead has read it already.')))
    expect(await screen.findByRole('alert')).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('img', { name: 'queued.png' })).toBeNull())
    expect(screen.getByRole('img', { name: 'mine.png' })).toBeTruthy()
    expect((busy as HTMLTextAreaElement).value).toBe('My own words')
  })

  it('sends a queued message now, with its images by their digests: out of the queue, and said again to interrupt the lead', async () => {
    const picture = { digest: 'f'.repeat(64), mediaType: 'image/png', bytes: 68, width: 1, height: 1, name: 'shot.png', unkept: null }
    const queued = items.you('Like this', { state: 'queued', interrupting: false }, [], [picture])
    const { client } = fakeClient({ getThread: vi.fn(async () => running({ items: [items.you('Add a retry'), queued] })) })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Send now' }))
    expect(client.takeBack).toHaveBeenCalledWith({ itemId: queued.id })
    await waitFor(() =>
      expect(client.send).toHaveBeenCalledWith({
        threadId: 'th1',
        body: 'Like this',
        disposition: 'interrupt_and_continue',
        images: [{ digest: 'f'.repeat(64), name: 'shot.png' }],
      }),
    )
    expect(screen.queryByRole('region', { name: /queued/ })).toBeNull()
  })

  it('sends nothing, and leaves the queue as it was, where the lead has the queued message already', async () => {
    const queued = items.you('Use the helper', { state: 'queued', interrupting: false })
    // Read again, it is as the runtime holds it.
    const { client } = fakeClient({ getThread: vi.fn(async () => running({ items: [items.you('Add a retry'), queued] })) })
    vi.mocked(client.takeBack).mockRejectedValueOnce(new Error('The lead has read it already.'))
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Send now' }))
    expect(await screen.findByRole('alert')).toBeTruthy()
    expect(client.send).not.toHaveBeenCalledWith(expect.objectContaining({ disposition: 'interrupt_and_continue' }))
    expect(screen.getByRole('region', { name: 'Queued' })).toBeTruthy()
  })

  it('puts a queued message sent now back in the composer where Althar doesn’t take it', async () => {
    const queued = items.you('Use the helper', { state: 'queued', interrupting: false })
    const { client } = fakeClient({ getThread: vi.fn(async () => running({ items: [items.you('Add a retry'), queued] })) })
    vi.mocked(client.send).mockRejectedValueOnce(new Error('Althar is restarting.'))
    withServices(<Task />, client)
    const busy = await screen.findByRole('textbox', { name: 'Add to the queue, or interrupt the lead' })
    await userEvent.click(await screen.findByRole('button', { name: 'Send now' }))
    await waitFor(() => expect((busy as HTMLTextAreaElement).value).toBe('Use the helper'))
  })

  it('changes how hard its lead thinks and its model, hands it to another agent, and stops it', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    withServices(<Task />, client)
    // The lead's model and effort, in the composer.
    await userEvent.click(await screen.findByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(await screen.findByRole('radio', { name: 'Low' }))
    await waitFor(() => expect(client.setEffort).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'claude-code', effort: 'low' }))
    // Every model is one step away, whichever agent offers it.
    await userEvent.click(screen.getByRole('button', { name: /All models/ }))
    const browser = await screen.findByRole('dialog')
    expect(within(browser).getByRole('button', { name: 'Use gpt-5.2' })).toBeTruthy()
    // An agent that is signed out offers nothing.
    expect(within(browser).queryByText(/OpenCode/)).toBeNull()
    await userEvent.click(within(browser).getByRole('button', { name: 'Use Claude Sonnet' }))
    await waitFor(() => expect(client.setModel).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'claude-code', model: 'sonnet' }))
    expect(client.setEffort).toHaveBeenCalledTimes(1)
    // Another agent's model hands the task to that agent, on its own effort, with what the person says next: nothing happens until then.
    await userEvent.click(screen.getByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(await screen.findByRole('radio', { name: /gpt-5\.2-codex/ }))
    await userEvent.keyboard('{Escape}')
    expect(await screen.findByText(/gpt-5\.2-codex takes over from Claude Opus when you send\./)).toBeTruthy()
    expect(client.switchAgent).not.toHaveBeenCalled()
    await userEvent.type(screen.getByRole('textbox', { name: /^Tell .* something$/ }), 'Over to you{Enter}')
    await waitFor(() =>
      expect(client.switchAgent).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'codex', model: 'gpt-5.2-codex', body: 'Over to you' }),
    )
    expect(client.send).not.toHaveBeenCalledWith(expect.objectContaining({ body: 'Over to you' }))
    expect(screen.queryByText(/takes over from/)).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'More for this task' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: /Stop the task/ }))
    expect(client.stopTask).toHaveBeenCalledWith({ taskId: 't1' })
  })

  it('says first in its menu the branch its work goes into, where it isn’t the default, and not in its bar (ADR-093)', async () => {
    await taskMenu({ toward: 'release/0.8.0' })
    expect(screen.getAllByRole('menuitem')[0]?.textContent).toContain('Into release/0.8.0')
    // Its bar says nothing of it.
    expect(screen.queryByText('Toward release/0.8.0')).toBeNull()
    expect(screen.getAllByText('release/0.8.0')).toHaveLength(1)
  })

  it('moves between this workspace and its workers from its menu, asking for a model where the lead’s isn’t offered (ADR-103)', async () => {
    const ready = {
      sandbox: { starts: true as const },
      tools: [{ name: 'git', version: '2.43.0' }],
      agents: [{ providerId: 'claude-code', starts: true }],
    }
    const capacity = { platform: 'linux' as const, architecture: 'x64' as const, cpuCores: 8, freeMemoryMib: 12_288, freeDiskMib: 81_920 }
    const runner = {
      workerId: `wrk_${'a'.repeat(32)}`,
      name: 'runner-1',
      providers: ['claude-code'],
      signedIn: ['claude-code'],
      busy: false,
      capacity,
      readiness: { ...ready, models: [{ providerId: 'claude-code', models: [{ id: 'sonnet', name: 'Claude Sonnet' }] }] },
    }
    const unready = {
      ...runner,
      workerId: `wrk_${'b'.repeat(32)}`,
      name: 'runner-2',
      readiness: { ...ready, sandbox: { starts: false as const, problem: 'NoUserNamespaces' }, models: [] },
    }
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread()),
      listProjectWorkers: vi.fn(async () => [runner, unready]),
      moveTaskTo: vi.fn(async () => ({ kind: 'waits' as const, why: 'Moves to runner-1 once its lead’s turn ends.' })),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
    const menu = await screen.findByRole('menu', { name: 'This task' })
    expect(
      within(menu)
        .getByRole('menuitemradio', { name: /This Mac/ })
        .getAttribute('aria-checked'),
    ).toBe('true')
    expect(
      within(menu)
        .getByRole('menuitemradio', { name: /runner-2/ })
        .getAttribute('aria-disabled'),
    ).toBe('true')
    // runner-1 doesn't offer the lead's Claude Opus: the person picks a model it does, and it moves with it.
    await userEvent.click(await within(menu).findByRole('menuitemradio', { name: /runner-1/ }))
    const asking = await screen.findByRole('dialog', { name: 'Move to runner-1' })
    expect(within(asking).getByText(/runner-1 doesn’t offer Claude Opus/u)).toBeTruthy()
    // It starts on the model runner-1 offers, which the person may change.
    expect(within(asking).getByRole('button', { name: /^Lead: Claude Sonnet/u })).toBeTruthy()
    await userEvent.click(within(asking).getByRole('button', { name: 'Move' }))
    await waitFor(() => expect(client.moveTaskTo).toHaveBeenCalledWith({ taskId: 't1', to: runner.workerId, lead: { model: 'sonnet' } }))
  })

  it('moves a worker’s task workspace where this workspace offers its lead’s model, with no question (ADR-103)', async () => {
    const runner = {
      workerId: `wrk_${'a'.repeat(32)}`,
      name: 'runner-1',
      providers: ['claude-code'],
      signedIn: ['claude-code'],
      busy: true,
      readiness: {
        sandbox: { starts: true as const },
        tools: [{ name: 'git', version: '2.43.0' }],
        agents: [{ providerId: 'claude-code', starts: true }],
        models: [{ providerId: 'claude-code', models: [{ id: 'opus', name: 'Claude Opus' }] }],
      },
    }
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...thread().task, workerId: runner.workerId } })),
      listProjectWorkers: vi.fn(async () => [runner]),
      moveTaskTo: vi.fn(async () => ({ kind: 'placed' as const, said: 'Moved to This Mac: its lead carries on there.' })),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
    const menu = await screen.findByRole('menu', { name: 'This task' })
    // Where it runs, at work on it, is where it is: not a reason it can't be there.
    const there = within(menu).getByRole('menuitemradio', { name: /runner-1/ })
    expect(there.getAttribute('aria-checked')).toBe('true')
    expect(there.getAttribute('aria-disabled')).not.toBe('true')
    // This workspace offers the lead's Claude Opus: it moves with no question.
    await userEvent.click(within(menu).getByRole('menuitemradio', { name: /This Mac/ }))
    await waitFor(() => expect(client.moveTaskTo).toHaveBeenCalledWith({ taskId: 't1', to: 'workspace' }))
    expect(screen.queryByRole('dialog', { name: /^Move to/u })).toBeNull()
  })

  it('offers a worker task only what its worker said, and only its agent’s default while that worker isn’t listed (ADR-103)', async () => {
    const workerId = `wrk_${'c'.repeat(32)}`
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...thread().task, workerId } })),
      listProjectWorkers: vi.fn(async () => []),
    })
    withServices(<Task />, client)
    await screen.findByText('Carrying on.')
    await userEvent.click(screen.getByRole('button', { name: /^Lead:/u }))
    // Nothing of this workspace's is offered, Codex's model among them: the worker hasn't said what it has.
    expect(await screen.findAllByRole('radio')).not.toHaveLength(0)
    expect(screen.queryByRole('radio', { name: /gpt-5\.2-codex/u })).toBeNull()
    expect(screen.queryByRole('radio', { name: /Claude Sonnet/u })).toBeNull()
    // Nor among all its models.
    await userEvent.click(screen.getByRole('button', { name: /All models/u }))
    const browser = await screen.findByRole('dialog')
    expect(within(browser).queryByRole('button', { name: 'Use gpt-5.2' })).toBeNull()
    expect(within(browser).queryByRole('button', { name: 'Use Claude Sonnet' })).toBeNull()
    await userEvent.keyboard('{Escape}')
  })

  it('offers stopping and abandoning in its menu while it works, as the runtime says', async () => {
    const { client, offered } = await taskMenu({})
    expect(offered).toEqual(['Open in Zed', 'Attach a pull request…', 'Save as preset', 'Stop the task', 'Abandon'])
    await userEvent.click(screen.getByRole('menuitem', { name: /Stop the task/ }))
    await waitFor(() => expect(client.stopTask).toHaveBeenCalledWith({ taskId: 't1' }))
  })

  it('offers resuming a task stopped in the middle of its step', async () => {
    const { client, offered } = await taskMenu({ phase: 'stopped', actions: ['resume', 'abandon'] }, null)
    expect(offered).toEqual(['Resume', 'Open in Zed', 'Attach a pull request…', 'Save as preset', 'Abandon'])
    expect(screen.getByText('Stopped')).toBeTruthy()
    await userEvent.click(screen.getByRole('menuitem', { name: /Resume/ }))
    await waitFor(() => expect(client.resumeTask).toHaveBeenCalledWith({ taskId: 't1' }))
  })

  it('says why its conflict wasn’t asked of its lead, over the composer, and Resolve now asks it', async () => {
    const why = 'Its folder isn’t on this computer, so Althar can’t merge main into it here.'
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ task: { ...thread().task, conflictUnsent: why } })) })
    withServices(<Task />, client)
    expect(await screen.findByText(`Conflicts with its default branch. ${why}`, { exact: false })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Resolve now' }))
    await waitFor(() => expect(client.resolveConflictsNow).toHaveBeenCalledWith({ taskId: 't1' }))
  })

  it('offers Resolve now where its lead couldn’t resolve its conflict, and Look again where Althar couldn’t look', async () => {
    const handed = 'The lead couldn’t resolve the conflict with main. change.txt still conflicts.'
    const first = fakeClient({ getThread: vi.fn(async () => thread({ task: { ...thread().task, handedBack: handed } })) })
    const view = withServices(<Task />, first.client)
    expect(await screen.findByText(handed, { exact: false })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Resolve now' }))
    await waitFor(() => expect(first.client.resolveConflictsNow).toHaveBeenCalledWith({ taskId: 't1' }))
    view.unmount()
    const why = 'Althar couldn’t fetch main to merge it with the branch here.'
    const second = fakeClient({ getThread: vi.fn(async () => thread({ task: { ...thread().task, conflictUnchecked: why } })) })
    withServices(<Task />, second.client)
    expect(await screen.findByText(`Couldn’t check for a conflict with its default branch. ${why}`, { exact: false })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Look again' }))
    await waitFor(() => expect(second.client.resolveConflictsNow).toHaveBeenCalledWith({ taskId: 't1' }))
  })

  it('takes Look again at once: why it waits goes as the press is made, and comes back only with the runtime saying it again', async () => {
    const why = 'Althar couldn’t fetch main to merge it with the branch here.'
    let answer: () => void = () => {}
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...thread().task, conflictUnchecked: why } })),
      resolveConflictsNow: vi.fn(() => new Promise<void>((done) => (answer = done))),
    })
    withServices(<Task />, client)
    const line = `Couldn’t check for a conflict with its default branch. ${why}`
    expect(await screen.findByText(line, { exact: false })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Look again' }))
    // Gone in the frame it was pressed, before the runtime answers.
    expect(screen.queryByText(line, { exact: false })).toBeNull()
    expect(client.resolveConflictsNow).toHaveBeenCalledWith({ taskId: 't1' })
    answer()
  })

  /**
   * Since when a worker was away, a new outage each time: what the person put aside of one stays aside for the window's
   * life, as the task view keeps it, so a test run again doesn't find its line put aside already.
   */
  let outages = 0
  const outage = () => new Date(Date.UTC(2026, 11, 8, 9) + ++outages * 60_000 + Math.floor(Math.random() * 1e9)).toISOString()

  // #1380's card stacked "Couldn't check for a conflict… isn't connected… Try again once it's back." over the same line again,
  // with Look again, which did nothing while its worker was away, and Try again.
  it('says once that its worker is away, as the one thing in its way, with Dismiss rather than a press that can’t help', async () => {
    const away = 'hermes-box isn’t connected. The lead’s work there comes in once it’s back.'
    const unchecked = 'The lead’s work on its worker hasn’t come in yet. hermes-box isn’t connected.'
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({ task: { ...thread().task, conflictUnchecked: unchecked, notInWorkspace: away, notInWorkspaceAwaySince: outage() } }),
      ),
    })
    withServices(<Task />, client)
    expect(await screen.findByText(away, { exact: false })).toBeTruthy()
    expect(screen.queryAllByText(/isn’t connected/u)).toHaveLength(1)
    expect(screen.queryByText(/Couldn’t check for a conflict/u)).toBeNull()
    expect(screen.queryByRole('button', { name: 'Look again' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Dismiss' }))
    expect(screen.queryByText(away, { exact: false })).toBeNull()
  })

  it('puts its worker away aside for that outage alone: once it was back, the next says itself again', async () => {
    const away = 'hermes-box isn’t connected. The lead’s work there comes in once it’s back.'
    const awayFrom = (since: string) => thread({ task: { ...thread().task, notInWorkspace: away, notInWorkspaceAwaySince: since } })
    let now = awayFrom(outage())
    const { client, emit } = fakeClient({ getThread: vi.fn(async () => now) })
    // The task changes, and its head is read again after it: however often the window reads it besides.
    const readAgain = async () => {
      const before = vi.mocked(client.getThread).mock.calls.length
      act(() => emit(changed('task', snapshot().task.id)))
      await waitFor(() => expect(vi.mocked(client.getThread).mock.calls.length).toBeGreaterThan(before))
    }
    withServices(<Task />, client)
    expect(await screen.findByText(away, { exact: false })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Dismiss' }))
    expect(screen.queryByText(away, { exact: false })).toBeNull()
    // Read again, still away: still put aside.
    await readAgain()
    expect(screen.queryByText(away, { exact: false })).toBeNull()
    // Back, then away again, in the same words: said again.
    now = thread()
    await readAgain()
    now = awayFrom(outage())
    await readAgain()
    expect(await screen.findByText(away, { exact: false })).toBeTruthy()
  })

  it('says over the composer why its Ship and Merge wait, while its lead’s last work is still on its worker', async () => {
    const why = 'hermes-box isn’t connected, so the task’s last work there hasn’t come back. Ship and Merge wait for it.'
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ task: { ...thread().task, notInWorkspace: why } })) })
    withServices(<Task />, client)
    expect(await screen.findByText(why)).toBeTruthy()
  })

  it('offers how its conflicts go, as its project says or otherwise, and nothing on the menu’s button while it goes by the project', async () => {
    const { client } = await taskMenu({ resolveConflicts: { task: null, project: true } })
    const choices = within(screen.getByRole('group', { name: 'Resolve conflicts automatically' }))
    const project = choices.getByRole('menuitemradio', { name: 'Project (on)' })
    expect(project.getAttribute('aria-checked')).toBe('true')
    expect(screen.getByRole('button', { name: 'More for this task' }).hasAttribute('aria-describedby')).toBe(false)
    await userEvent.click(choices.getByRole('menuitemradio', { name: 'Off' }))
    await waitFor(() => expect(client.setTaskResolveConflicts).toHaveBeenCalledWith({ taskId: 't1', resolveConflicts: false }))
  })

  it('says on its menu’s button where its lead resolves conflicts otherwise than its project, and not where it is the same', async () => {
    const shownFor = async (own: boolean, project: boolean) => {
      const { client } = fakeClient({
        getThread: vi.fn(async () => thread({ task: { ...thread().task, resolveConflicts: { task: own, project } } })),
      })
      const view = withServices(<Task />, client)
      const button = await screen.findByRole('button', { name: 'More for this task' })
      const said = button.hasAttribute('aria-describedby')
        ? document.getElementById(button.getAttribute('aria-describedby') ?? '')?.textContent
        : null
      view.unmount()
      return said
    }
    expect(await shownFor(true, false)).toBe('Resolve conflicts automatically: on')
    expect(await shownFor(false, true)).toBe('Resolve conflicts automatically: off')
    expect(await shownFor(true, true)).toBeNull()
  })

  it('holds allowing everything on where its project allows everything, and opens the project’s rules from it', async () => {
    const onRules = vi.fn()
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...thread().task, allowEverything: { task: false, project: true } } })),
    })
    withServices(<Task onRules={onRules} />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
    const held = await screen.findByRole('menuitem', { name: 'Allow everything on this task' })
    expect(held.textContent).toContain('On for the project, in its Rules')
    await userEvent.click(held)
    expect(onRules).toHaveBeenCalledOnce()
    expect(client.setTaskAllowEverything).not.toHaveBeenCalled()
  })

  it('allows everything on it from its menu', async () => {
    const { client } = await taskMenu({})
    await userEvent.click(screen.getByRole('menuitemcheckbox', { name: /Allow everything on this task/ }))
    await waitFor(() => expect(client.setTaskAllowEverything).toHaveBeenCalledWith({ taskId: 't1', allowEverything: true }))
  })

  it('says why a call the project always asks about has no always allow, and allows everything on the task from it', async () => {
    const call = {
      id: 'a1',
      kind: 'permission' as const,
      stuck: null,
      title: 'Run make deploy',
      reason: 'Deploying or publishing always asks.',
      command: 'make deploy',
      held: true,
      createdAt: '2026-09-29T12:00:00.000Z',
    }
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ attention: [call, { ...call, id: 'a2', held: false, command: 'git push' }] })),
    })
    withServices(<Task />, client)
    await screen.findByText(/always asks about this\./)
    await userEvent.click(screen.getByRole('button', { name: 'Allow everything on this task' }))
    await waitFor(() => expect(client.setTaskAllowEverything).toHaveBeenCalledWith({ taskId: 't1', allowEverything: true }))
  })

  it('offers its folder for a plain task with no branch, and none where it has no worktree', async () => {
    const plain = await taskMenu({ phase: 'ready', branch: null, actions: ['abandon'] }, null)
    expect(plain.offered).toEqual(['Open in Zed', 'Attach a pull request…', 'Save as preset', 'Abandon'])
    plain.view.unmount()
    expect((await taskMenu({ phase: 'held', branch: null, worktree: null, actions: ['abandon'] }, null)).offered).toEqual([
      'Save as preset',
      'Abandon',
    ])
  })

  it('offers no say on its conflicts once it settles', async () => {
    const { offered } = await taskMenu({ phase: 'settled', state: 'done', actions: [] }, null)
    expect(offered).toEqual(['Open in Zed', 'Save as preset'])
    expect(screen.queryByRole('menuitemradio')).toBeNull()
  })

  it('offers starting its plan now while it waits to start', async () => {
    const { client, offered } = await taskMenu({ phase: 'held', actions: ['start', 'abandon'], planId: 'pln1' }, null)
    expect(offered).toEqual(['Start now', 'Open in Zed', 'Attach a pull request…', 'Save as preset', 'Abandon'])
    await userEvent.click(screen.getByRole('menuitem', { name: /Start now/ }))
    await waitFor(() => expect(client.startPlan).toHaveBeenCalledWith({ planId: 'pln1' }))
  })

  it('offers holding its plan while it counts down or waits for a free agent, from its menu, and then only starting', async () => {
    const onBoard = (overrides: object) => ({
      ...card({ taskId: 't1', threadId: 'th1', ...overrides }),
      state: 'open',
      createdAt: '',
      settledAt: null,
      changed: null,
      here: [],
    })
    const opened = async (phase: 'planned' | 'running' | 'held', extra: object, actions: string[]) => {
      const { client } = fakeClient({
        getThread: vi.fn(async () =>
          thread({ task: { ...thread().task, phase, actions: actions as never, planId: 'pln1' }, session: null }),
        ),
        getBoard: vi.fn(async () => ({ cursor: 1, tasks: [onBoard({ phase, ...extra })], calls: [], settledTotal: 0 })),
      })
      const view = withServices(<Task />, client)
      await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
      await screen.findAllByRole('menuitem')
      return { client, view }
    }

    // Counting down: Start now, and Hold.
    const counting = await opened('planned', {}, ['start', 'abandon'])
    expect(await screen.findByRole('menuitem', { name: /Hold/ })).toBeTruthy()
    await userEvent.click(screen.getByRole('menuitem', { name: /Hold/ }))
    await waitFor(() => expect(counting.client.holdPlan).toHaveBeenCalledWith({ planId: 'pln1' }))
    counting.view.unmount()

    // Started, waiting for a free agent: nothing to start, but it can be held.
    const queued = await opened('running', { queued: { busy: 4, atOnce: 4 }, planWaits: true, holdable: true }, ['stop', 'abandon'])
    expect(await screen.findByRole('menuitem', { name: /Hold/ })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: /Start now/ })).toBeNull()
    await userEvent.click(screen.getByRole('menuitem', { name: /Hold/ }))
    await waitFor(() => expect(queued.client.holdPlan).toHaveBeenCalledWith({ planId: 'pln1' }))
    queued.view.unmount()

    // Held: only Start.
    await opened('held', {}, ['start', 'abandon'])
    expect(await screen.findByRole('menuitem', { name: /Start now/ })).toBeTruthy()
    expect(screen.queryByRole('menuitem', { name: /Hold/ })).toBeNull()
  })

  it('changes the team of its plan before it begins, from its menu and its composer’s picker, in one dialog', async () => {
    const held = {
      ...card({ taskId: 't1', threadId: 'th1', phase: 'held' }),
      state: 'open',
      createdAt: '',
      settledAt: null,
      changed: null,
      here: [],
    }
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({ task: { ...thread().task, phase: 'held', actions: ['start', 'abandon'], planId: 'pln1' }, session: null }),
      ),
      getBoard: vi.fn(async () => ({ cursor: 1, tasks: [held], calls: [], settledTotal: 0 })),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: /Change the team…/ }))
    const dialog = await screen.findByRole('dialog', { name: 'Team' })
    expect(within(dialog).getByText('It knows the code.')).toBeTruthy()
    await userEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Team' })).toBeNull())

    // The composer's picker closes, then opens the same dialog.
    await userEvent.click(screen.getByRole('button', { name: /^Lead:/ }))
    await userEvent.click(await screen.findByRole('button', { name: 'Change the team…' }))
    expect(await screen.findByRole('dialog', { name: 'Team' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'All models' })).toBeNull()
  })

  it('offers a change of team while it is at work, and not once it is settled or abandoned', async () => {
    const onBoard = (phase: 'running' | 'ready' | 'settled') => ({
      ...card({ taskId: 't1', threadId: 'th1', phase, step: phase === 'running' ? 'implement' : null }),
      state: phase === 'settled' ? 'done' : 'open',
      createdAt: '',
      settledAt: null,
      changed: null,
      here: [],
    })
    const opened = async (phase: 'running' | 'ready' | 'settled') => {
      const { client } = fakeClient({
        getThread: vi.fn(async () =>
          thread({ task: { ...thread().task, phase, actions: phase === 'running' ? ['stop', 'abandon'] : [] } }),
        ),
        getBoard: vi.fn(async () => ({ cursor: 1, tasks: [onBoard(phase)], calls: [], settledTotal: 0 })),
      })
      const view = withServices(<Task />, client)
      await waitFor(() => expect(client.getBoard).toHaveBeenCalled())
      await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
      await screen.findAllByRole('menuitem')
      return view
    }
    for (const phase of ['running', 'ready'] as const) {
      const view = await opened(phase)
      expect(await screen.findByRole('menuitem', { name: /Change the team…/ })).toBeTruthy()
      view.unmount()
    }
    await opened('settled')
    expect(screen.queryByRole('menuitem', { name: /Change the team…/ })).toBeNull()
  })

  it('opens the team of a task at work from its menu, and saves no change when nothing was edited', async () => {
    const running = {
      ...card({ taskId: 't1', threadId: 'th1', phase: 'running', step: 'implement', reviewerChange: 'now' }),
      state: 'open',
      createdAt: '',
      settledAt: null,
      changed: null,
      here: [],
    }
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...thread().task, phase: 'running', actions: ['stop', 'abandon'] } })),
      getBoard: vi.fn(async () => ({ cursor: 1, tasks: [running], calls: [], settledTotal: 0 })),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: /Change the team…/ }))
    const dialog = within(await screen.findByRole('dialog', { name: 'Team' }))
    expect(dialog.getByText('From its next turn.')).toBeTruthy()
    expect(dialog.queryByRole('button', { name: 'Start' })).toBeNull()
    await userEvent.click(dialog.getByRole('button', { name: 'Save' }))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Team' })).toBeNull())
    expect(client.changeTeam).not.toHaveBeenCalled()
    expect(client.changePlan).not.toHaveBeenCalled()
  })

  it('marks each of its draft pull requests ready from its menu, in turn', async () => {
    const drafts = [change({ draft: true }), change({ draft: true, number: 1207, url: 'https://github.com/kestrel/web/pull/1207' })]
    const { client, offered } = await taskMenu(
      { phase: 'ready', actions: ['abandon'], changes: [...drafts, change({ state: 'merged' })] },
      null,
    )
    expect(offered).toEqual(['Mark ready for review', 'Open in Zed', 'Attach a pull request…', 'Save as preset', 'Abandon'])
    await userEvent.click(screen.getByRole('menuitem', { name: /Mark ready for review/ }))
    await waitFor(() => expect(client.markReady).toHaveBeenCalledTimes(2))
    expect(vi.mocked(client.markReady).mock.calls).toEqual(drafts.map((one) => [{ taskId: 't1', url: one.url }]))
  })

  it('says an abandoned task was abandoned, and offers reopening it, and only its folder once merged', async () => {
    const drafts = [change({ draft: true })]
    const abandoned = await taskMenu({ phase: 'settled', state: 'abandoned', actions: ['reopen'], changes: drafts }, null)
    expect(abandoned.offered).toEqual(['Reopen', 'Open in Zed', 'Save as preset'])
    expect(screen.getByText('Abandoned')).toBeTruthy()
    await userEvent.click(screen.getByRole('menuitem', { name: /Reopen/ }))
    await waitFor(() => expect(abandoned.client.reopenTask).toHaveBeenCalledWith({ taskId: 't1' }))
    abandoned.view.unmount()
    // Merged, it is done for good.
    expect((await taskMenu({ phase: 'settled', state: 'done', actions: [] }, null)).offered).toEqual(['Open in Zed', 'Save as preset'])
  })

  it('offers abandoning a merged task with commits after its pull request, which keep it in Needs you: it stays merged', async () => {
    const after = await taskMenu(
      {
        phase: 'ready',
        state: 'done',
        actions: ['leaveOut'],
        changes: [change({ state: 'merged' })],
        unshipped: { commits: 1, add: 300, del: 304 },
      },
      null,
    )
    expect(after.offered).toEqual(['Open in Zed', 'Save as preset', 'Abandon'])
    expect(screen.getByRole('menuitem', { name: /Abandon/ }).textContent).toContain('Its pull request stays merged.')
    await userEvent.click(screen.getByRole('menuitem', { name: /Abandon/ }))
    // Asked first, it says what stays merged and what is left out, and offers no reopening.
    const dialog = await screen.findByRole('dialog')
    expect(dialog.textContent).toContain('stays merged.')
    expect(dialog.textContent).toContain('The commit after it goes in no pull request.')
    expect(dialog.textContent).not.toContain('reopen')
    await userEvent.click(within(dialog).getByRole('button', { name: 'Abandon task' }))
    await waitFor(() => expect(after.client.leaveOutCommits).toHaveBeenCalledWith({ taskId: 't1' }))
    expect(after.client.abandonTask).not.toHaveBeenCalled()
  })

  it('renames a task in its header: pressing the title edits it where it is, Enter keeps it and Escape puts it back', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
    withServices(<Task />, client)
    const title = thread().task.title
    // Escape puts it back, and nothing is sent.
    await userEvent.click(await screen.findByRole('button', { name: `Rename: ${title}` }))
    const field = screen.getByRole('textbox', { name: 'Rename' })
    expect((field as HTMLInputElement).value).toBe(title)
    expect(field.getAttribute('maxlength')).toBe('60')
    await userEvent.type(field, ' and more{Escape}')
    expect(screen.queryByRole('textbox', { name: 'Rename' })).toBeNull()
    expect(client.renameTask).not.toHaveBeenCalled()
    // An emptied title isn't kept: Enter says so and stays, and leaving puts it back.
    await userEvent.click(screen.getByRole('button', { name: `Rename: ${title}` }))
    await userEvent.clear(screen.getByRole('textbox', { name: 'Rename' }))
    await userEvent.keyboard('{Enter}')
    expect(screen.getByRole('alert').textContent).toBe('Give the task a title.')
    await userEvent.tab()
    expect(screen.queryByRole('textbox', { name: 'Rename' })).toBeNull()
    expect(client.renameTask).not.toHaveBeenCalled()
    // Enter keeps what was typed, trimmed, once.
    await userEvent.click(screen.getByRole('button', { name: `Rename: ${title}` }))
    await userEvent.clear(screen.getByRole('textbox', { name: 'Rename' }))
    await userEvent.type(screen.getByRole('textbox', { name: 'Rename' }), '  Retry the checkout {Enter}')
    await waitFor(() => expect(client.renameTask).toHaveBeenCalledTimes(1))
    expect(client.renameTask).toHaveBeenCalledWith({ taskId: 't1', title: 'Retry the checkout' })
    expect(screen.queryByRole('textbox', { name: 'Rename' })).toBeNull()
    // One that didn't go through is what the next opens on.
    vi.mocked(client.renameTask).mockRejectedValueOnce(new ApiError({ reason: 'SqlError', message: 'Althar couldn’t record that.' }))
    await userEvent.click(screen.getByRole('button', { name: `Rename: ${title}` }))
    await userEvent.clear(screen.getByRole('textbox', { name: 'Rename' }))
    await userEvent.keyboard('Retry it all{Enter}')
    expect(await screen.findByText('Althar couldn’t record that.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: `Rename: ${title}` }))
    expect(screen.getByRole<HTMLInputElement>('textbox', { name: 'Rename' }).value).toBe('Retry it all')
    await userEvent.keyboard('{Escape}')
    vi.mocked(client.renameTask).mockClear()
    // From the menu too.
    await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: /Rename/ }))
    const again = await screen.findByRole('textbox', { name: 'Rename' })
    await waitFor(() => expect(document.activeElement).toBe(again))
  })

  it('attaches a pull request from its menu, asking before it starts the branch from that one’s head', async () => {
    const { client } = fakeClient()
    vi.mocked(client.attachPullRequest)
      .mockResolvedValueOnce({ kind: 'start', name: 'PR #185', source: 'permission-card-enter', started: false, kept: 0, own: 2 })
      .mockRejectedValueOnce(new ApiError({ reason: 'AttachRefused', message: 'Its lead is at work in its worktree.' }))
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: /Attach a pull request…/ }))
    const asked = await screen.findByRole('dialog', { name: 'Attach a pull request' })
    await userEvent.type(
      within(asked).getByRole('textbox', { name: 'Its link or number' }),
      'https://github.com/AltharIDE/althar/pull/185{Enter}',
    )
    await waitFor(() =>
      expect(client.attachPullRequest).toHaveBeenCalledWith({
        taskId: 't1',
        pullRequest: 'https://github.com/AltharIDE/althar/pull/185',
        start: false,
      }),
    )
    // Its branch isn't based on that one's head: it says what starting there keeps, and starts only when pressed.
    const start = await screen.findByRole('dialog', { name: 'Start from PR #185’s head?' })
    expect(start.textContent).toContain('Its 2 own commits go on top.')
    await userEvent.click(within(start).getByRole('button', { name: 'Start from its head' }))
    expect(await within(screen.getByRole('dialog')).findByRole('alert')).toBeTruthy()
    await userEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Start from its head' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(client.attachPullRequest).toHaveBeenCalledTimes(3)
    expect(client.attachPullRequest).toHaveBeenLastCalledWith({
      taskId: 't1',
      pullRequest: 'https://github.com/AltharIDE/althar/pull/185',
      start: true,
    })
  })

  it('asks before abandoning, saying what stays, and abandons on the person’s say-so', async () => {
    const pr = change({ state: 'open' })
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ task: { ...thread().task, changes: [pr] } })) })
    vi.mocked(client.abandonTask).mockRejectedValueOnce(
      new ApiError({ reason: 'TaskRefused', message: 'The task is merged, so it stays done.' }),
    )
    withServices(<Task />, client)
    const abandon = async () => {
      await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
      await userEvent.click(await screen.findByRole('menuitem', { name: /Abandon/ }))
      return screen.findByRole('dialog', { name: 'Abandon this task?' })
    }
    const asked = await abandon()
    expect(asked.textContent).toContain('Its branch and worktree stay.')
    // Its pull request is offered to close on GitHub, on; its branch there to delete, off.
    expect(within(asked).getByRole('checkbox', { name: `Close pull request ${pr.prefix}${pr.number} on GitHub` })).toHaveProperty(
      'ariaChecked',
      'true',
    )
    expect(within(asked).getByRole('checkbox', { name: 'Delete its branch on GitHub' })).toHaveProperty('ariaChecked', 'false')
    // Cancelled, nothing happens.
    await userEvent.click(within(asked).getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(client.abandonTask).not.toHaveBeenCalled()
    // Refused, it says why and stays open; then it goes.
    await userEvent.click(within(await abandon()).getByRole('button', { name: 'Abandon task' }))
    expect(await within(screen.getByRole('dialog')).findByRole('alert')).toBeTruthy()
    await userEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Abandon task' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(client.abandonTask).toHaveBeenCalledTimes(2)
    expect(client.abandonTask).toHaveBeenLastCalledWith({ taskId: 't1' })
    // Abandoned, its pull request is closed on its host, as the person left it on: only then.
    expect(client.closePullRequest).toHaveBeenCalledTimes(1)
    expect(client.closePullRequest).toHaveBeenCalledWith({ taskId: 't1', url: pr.url, deleteBranch: false })
  })

  /** A task with its pull request open, its abandon dialog open: the client, the pull request and the dialog. */
  const abandoning = async () => {
    const pr = change({ state: 'open' })
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ task: { ...thread().task, changes: [pr] } })) })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'More for this task' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: /Abandon/ }))
    const dialog = await screen.findByRole('dialog', { name: 'Abandon this task?' })
    return { client, pr, dialog, close: `Close pull request ${pr.prefix}${pr.number} on GitHub` }
  }

  it('abandons with its pull request left open on its host where the person turns closing off', async () => {
    const { client, dialog, close } = await abandoning()
    await userEvent.click(within(dialog).getByRole('checkbox', { name: close }))
    // Left open, its branch there can't be deleted alone.
    expect(within(dialog).queryByRole('checkbox', { name: 'Delete its branch on GitHub' })).toBeNull()
    await userEvent.click(within(dialog).getByRole('button', { name: 'Abandon task' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(client.abandonTask).toHaveBeenCalledWith({ taskId: 't1' })
    expect(client.closePullRequest).not.toHaveBeenCalled()
  })

  it('deletes its pull request’s branch on its host too where the person says', async () => {
    const { client, pr, dialog } = await abandoning()
    await userEvent.click(within(dialog).getByRole('checkbox', { name: 'Delete its branch on GitHub' }))
    await userEvent.click(within(dialog).getByRole('button', { name: 'Abandon task' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(client.closePullRequest).toHaveBeenCalledWith({ taskId: 't1', url: pr.url, deleteBranch: true })
  })

  it('says a pull request its host wouldn’t close is still open, and offers to close it again', async () => {
    const { client, pr, dialog } = await abandoning()
    vi.mocked(client.closePullRequest).mockRejectedValueOnce(
      new ApiError({
        reason: 'ConnectorFailed',
        message: 'GitHub won’t let this account do that: Resource not accessible by integration.',
      }),
    )
    await userEvent.click(within(dialog).getByRole('button', { name: 'Abandon task' }))
    // Abandoned all the same: the dialog says so, and why the pull request is still open.
    const after = await screen.findByRole('dialog', { name: 'Task abandoned' })
    expect(within(after).getByRole('alert').textContent).toBe(
      `PR ${pr.prefix}${pr.number} is still open. GitHub won’t let this account do that: Resource not accessible by integration.`,
    )
    expect(client.abandonTask).toHaveBeenCalledTimes(1)
    await userEvent.click(within(after).getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(client.closePullRequest).toHaveBeenCalledTimes(2)
  })

  it('says when abandoning only what stays: nothing of what stops, and nothing at all for a task with no worktree', async () => {
    const ask = async (task: Partial<ThreadSnapshot['task']>) => {
      const { view } = await taskMenu(task, null)
      await userEvent.click(screen.getByRole('menuitem', { name: /Abandon/ }))
      const asked = await screen.findByRole('dialog', { name: 'Abandon this task?' })
      return { view, said: asked.textContent ?? '' }
    }
    const planned = await ask({ phase: 'held', actions: ['start', 'abandon'], planId: 'pln1' })
    expect(planned.said).toContain('Its branch and worktree stay.')
    expect(planned.said).not.toContain('start')
    planned.view.unmount()
    const still = await ask({ phase: 'stopped', actions: ['abandon'], worktree: null, branch: null })
    expect(still.said).not.toContain('stay')
  })

  it('reopens an abandoned task when the person writes to it, then gives the lead their words first', async () => {
    const base = snapshot()
    const lead = { agentId: 'claude-code', model: 'opus', account: null }
    const abandoned = thread({ task: { ...base.task, phase: 'settled', state: 'abandoned', actions: ['reopen'], lead }, session: null })
    // Reopened, it stands where it was: stopped in the middle of its step, or with nothing to carry on.
    const reopened = (actions: ThreadSnapshot['task']['actions']) =>
      thread({ task: { ...base.task, phase: 'stopped', state: 'open', actions, lead }, session: null })
    const writes = async (after: ThreadSnapshot) => {
      let open = false
      const { client } = fakeClient({
        getThread: vi.fn(async () => (open ? after : abandoned)),
        reopenTask: vi.fn(async () => {
          open = true
        }),
      })
      const view = withServices(<Task />, client)
      await waitFor(() => expect(client.status).toHaveBeenCalled())
      await userEvent.type(await screen.findByRole('textbox', { name: /^Tell .* something$/ }), 'Carry on{Enter}')
      await waitFor(() => expect(client.send).toHaveBeenCalledWith({ threadId: 'th1', body: 'Carry on', disposition: 'after_current' }))
      // Reopened first, as its menu would: the message goes to an open task.
      expect(client.reopenTask).toHaveBeenCalledWith({ taskId: 't1' })
      expect(vi.mocked(client.reopenTask).mock.invocationCallOrder[0]).toBeLessThan(vi.mocked(client.send).mock.invocationCallOrder[0] ?? 0)
      return { client, view }
    }
    const resumed = await writes(reopened(['resume', 'abandon']))
    await waitFor(() =>
      expect(resumed.client.resumeTask).toHaveBeenCalledWith({ taskId: 't1', agentId: 'claude-code', model: 'opus', effort: null }),
    )
    expect(resumed.client.startSession).not.toHaveBeenCalled()
    resumed.view.unmount()
    const started = await writes(reopened(['abandon']))
    await waitFor(() =>
      expect(started.client.startSession).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'claude-code', model: 'opus' }),
    )
    expect(started.client.resumeTask).not.toHaveBeenCalled()
  })

  it('says why an abandoned task can’t be reopened when the person writes to it, and sends nothing', async () => {
    const base = snapshot()
    const abandoned = thread({
      task: {
        ...base.task,
        phase: 'settled',
        state: 'abandoned',
        actions: ['reopen'],
        lead: { agentId: 'claude-code', model: 'opus', account: null },
      },
      session: null,
    })
    const { client } = fakeClient({
      getThread: vi.fn(async () => abandoned),
      reopenTask: vi.fn(async () =>
        Promise.reject(
          new ApiError({
            reason: 'TaskRefused',
            message: 'The task’s worktree and its branch are both gone, so it can’t be reopened on them.',
          }),
        ),
      ),
    })
    withServices(<Task />, client)
    await waitFor(() => expect(client.status).toHaveBeenCalled())
    await userEvent.type(await screen.findByRole('textbox', { name: /^Tell .* something$/ }), 'Carry on{Enter}')
    expect(await screen.findByText(/can’t be reopened on them/)).toBeTruthy()
    expect(client.send).not.toHaveBeenCalled()
    expect(client.startSession).not.toHaveBeenCalled()
  })

  it('resumes a task stopped in the middle of its step with what the person says, on the lead picked', async () => {
    const base = snapshot()
    const stopped = thread({
      task: {
        ...base.task,
        phase: 'stopped',
        actions: ['resume', 'abandon'],
        lead: { agentId: 'claude-code', model: 'opus', account: null },
      },
      session: null,
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => stopped) })
    withServices(<Task />, client)
    await waitFor(() => expect(client.status).toHaveBeenCalled())
    await userEvent.type(await screen.findByRole('textbox', { name: /^Tell .* something$/ }), 'Use the new client{Enter}')
    await waitFor(() =>
      expect(client.resumeTask).toHaveBeenCalledWith({ taskId: 't1', agentId: 'claude-code', model: 'opus', effort: null }),
    )
    // Queued first, so it is the lead's first word; and no lead is started beside the run.
    expect(client.send).toHaveBeenCalledWith({ threadId: 'th1', body: 'Use the new client', disposition: 'after_current' })
    expect(vi.mocked(client.send).mock.invocationCallOrder[0]).toBeLessThan(vi.mocked(client.resumeTask).mock.invocationCallOrder[0] ?? 0)
    expect(client.startSession).not.toHaveBeenCalled()
  })

  it('opens the draft pull request of work on its branch whenever no agent is at work on it', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ session: null, task: { ...snapshot().task, phase: 'ready', commits: 2 } })),
    })
    const view = withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Open a draft pull request' }))
    await waitFor(() => expect(client.openChange).toHaveBeenCalledWith({ taskId: 't1' }))
    view.unmount()
    // Stopped, its run waiting to be carried on: what it has goes up as a draft all the same.
    const stopped = fakeClient({
      getThread: vi.fn(async () =>
        thread({ session: null, task: { ...snapshot().task, phase: 'stopped', commits: 2, actions: ['resume', 'abandon'] } }),
      ),
    })
    const halted = withServices(<Task />, stopped.client)
    await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
    await userEvent.click(await screen.findByRole('button', { name: 'Open a draft pull request' }))
    await waitFor(() => expect(stopped.client.openChange).toHaveBeenCalledWith({ taskId: 't1' }))
    halted.unmount()
    // Its lead's turn cut short with its run still going, its branch on GitHub already: Althar opens it, not GitHub's own page.
    const pushed = {
      name: 'origin',
      branch: 'althar/add-a-retry',
      pushed: true,
      ahead: 0,
      newPullRequest: 'https://github.com/acme/web/pull/new/x',
    }
    const interrupted = fakeClient({
      getThread: vi.fn(async () => {
        const base = thread({ session: null, task: { ...snapshot().task, phase: 'stopped', commits: 2, actions: ['stop', 'abandon'] } })
        const here = [{ repository: 'kestrel', name: 'kestrel', branch: 'main', head: 'abc111', remote: pushed }]
        return { ...base, task: { ...base.task, here } }
      }),
    })
    const cut = withServices(<Task />, interrupted.client)
    await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
    const card = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(card.queryByRole('link', { name: /Open a pull request/ })).toBeNull()
    await userEvent.click(card.getByRole('button', { name: 'Open a draft pull request' }))
    await waitFor(() => expect(interrupted.client.openChange).toHaveBeenCalledWith({ taskId: 't1' }))
    cut.unmount()
    // Its lead at work: its run opens it as it ends.
    const working = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...snapshot().task, phase: 'running', commits: 2, actions: ['stop', 'abandon'] } })),
    })
    const busy = withServices(<Task />, working.client)
    await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
    expect(await screen.findByRole('article', { name: 'Add a retry' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Open a draft pull request' })).toBeNull()
    busy.unmount()
    // With its host not connected, connecting it is what opens one.
    const unconnected = fakeClient({
      getThread: vi.fn(async () => ({
        ...thread({ session: null, task: { ...snapshot().task, phase: 'ready', commits: 2 } }),
        host: { product: 'github' as const, name: 'GitHub', webUrl: 'https://github.com', connected: false },
      })),
    })
    withServices(<Task />, unconnected.client)
    expect(await screen.findByRole('button', { name: 'Connect GitHub' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Open a draft pull request' })).toBeNull()
  })

  it('merges work that ended on its branch here, up to the heads it showed', async () => {
    const here = [
      { repository: 'api', name: 'api', branch: 'main', head: 'abc111' },
      { repository: 'web', name: 'web', branch: 'develop', head: 'def222' },
    ]
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ session: null, task: { ...snapshot().task, phase: 'ready', commits: 2, here } })),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Merge into each default branch on this Mac' }))
    await waitFor(() =>
      expect(client.mergeHere).toHaveBeenCalledWith({
        taskId: 't1',
        heads: [
          { repository: 'api', head: 'abc111' },
          { repository: 'web', head: 'def222' },
        ],
      }),
    )
  })

  it('merges a repository that ended on its branch here, beside the pull request of the rest', async () => {
    const here = [
      { repository: 'tools', name: 'tools', branch: 'main', head: 'abc111' },
      { repository: 'docs', name: 'docs', branch: 'main', head: 'def222' },
    ]
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({ session: null, task: { ...snapshot().task, phase: 'ready', commits: 2, here, changes: [change()] } }),
      ),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Merge tools and docs into main on this Mac' }))
    await waitFor(() =>
      expect(client.mergeHere).toHaveBeenCalledWith({
        taskId: 't1',
        heads: [
          { repository: 'tools', head: 'abc111' },
          { repository: 'docs', head: 'def222' },
        ],
      }),
    )
    // Its pull request is open already.
    expect(screen.queryByRole('button', { name: 'Open a draft pull request' })).toBeNull()
  })

  it('keeps the person’s pinned models in this window, and their default efforts in Althar', async () => {
    // The runtime keeps defaults: what is set is what the models say when read again.
    const kept = new Map<string, Array<{ model: string; effort: string }>>()
    const getModels = vi.fn(async () => models.map((offered) => ({ ...offered, defaults: kept.get(offered.agentId) ?? [] })))
    const setDefaultEffort = vi.fn(async (input: { agentId: string; model: string; effort: string }) => {
      kept.set(input.agentId, [...(kept.get(input.agentId) ?? []), { model: input.model, effort: input.effort }])
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => thread()), getModels, setDefaultEffort })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Lead: Claude Opus High' }))
    // Until the person pins one, each agent's current model is pinned; the one in use shows first.
    const pinned = await screen.findByRole('radiogroup', { name: 'Pinned models' })
    expect(
      within(pinned)
        .getAllByRole('radio')
        .map((radio) => radio.textContent),
    ).toEqual(['Claude Opus, via Claude Code', 'Claude Code default, via Claude Code', 'gpt-5.2-codex, via Codex'])
    // High is not what Claude Code is on; the person makes it Opus's.
    expect(screen.getByText(/default Medium/)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Make this default' }))
    expect(setDefaultEffort).toHaveBeenCalledWith({ agentId: 'claude-code', model: 'opus', effort: 'high' })
    expect(await screen.findByText('Claude Opus default')).toBeTruthy()

    await userEvent.click(screen.getByRole('button', { name: /All models/ }))
    const browser = await screen.findByRole('dialog')
    await userEvent.click(within(browser).getByRole('button', { name: 'Pin Claude Opus' }))
    await userEvent.click(within(browser).getByRole('combobox', { name: 'Default effort for gpt-5.2' }))
    await userEvent.click(await screen.findByRole('option', { name: 'Extra high' }))
    await waitFor(() => expect(setDefaultEffort).toHaveBeenCalledWith({ agentId: 'codex', model: 'gpt-5.2', effort: 'extra-high' }))
    await userEvent.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(JSON.parse(window.localStorage.getItem('althar.models') ?? '{}')).toEqual({
      pins: ['claude-code:default', 'codex:gpt-5.2-codex', 'claude-code:opus'],
    })

    // A model with the person's default effort starts on it.
    await userEvent.click(screen.getByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(screen.getByRole('button', { name: /All models/ }))
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Use gpt-5.2' }))
    await userEvent.type(screen.getByRole('textbox', { name: /^Tell .* something$/ }), 'Go{Enter}')
    await waitFor(() =>
      expect(client.switchAgent).toHaveBeenCalledWith({
        threadId: 'th1',
        agentId: 'codex',
        model: 'gpt-5.2',
        effort: 'extra-high',
        body: 'Go',
      }),
    )
  })

  it('leaves a lead at work alone when another agent is picked, until the person says something, and keeps it if asked', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ session: { ...snapshot().session!, turnRunning: true } })) })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(await screen.findByRole('radio', { name: /gpt-5\.2-codex/ }))
    await userEvent.keyboard('{Escape}')
    expect(await screen.findByText(/gpt-5\.2-codex takes over from Claude Opus when you send\./)).toBeTruthy()
    // The picker says who will lead; the lead at work goes on.
    expect(screen.getByRole('button', { name: /^Lead: gpt-5\.2-codex/ })).toBeTruthy()
    expect([client.switchAgent, client.interrupt, client.setModel].map((call) => vi.mocked(call).mock.calls.length)).toEqual([0, 0, 0])
    await userEvent.click(screen.getByRole('button', { name: 'Keep Claude Opus' }))
    expect(screen.queryByText(/takes over from/)).toBeNull()
    expect(screen.getByRole('button', { name: 'Lead: Claude Opus High' })).toBeTruthy()
    // From every model too; what the person says then is the new lead's, not a message queued for the old one.
    await userEvent.click(screen.getByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(screen.getByRole('button', { name: /All models/ }))
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Use gpt-5.2' }))
    await userEvent.type(screen.getByRole('textbox', { name: /^Add to the queue/ }), 'Take it from here{Enter}')
    await waitFor(() =>
      expect(client.switchAgent).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'codex', model: 'gpt-5.2', body: 'Take it from here' }),
    )
    expect(client.send).not.toHaveBeenCalled()
    // Its own models change without waiting.
    await userEvent.click(screen.getByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(await screen.findByRole('radio', { name: /Claude Code default/ }))
    await waitFor(() => expect(client.setModel).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'claude-code', model: 'default' }))
  })

  it('answers what the rules keep for the person, several as one stack', async () => {
    const call = {
      id: 'a1',
      kind: 'permission' as const,
      stuck: null,
      title: 'Run git push',
      reason: 'Pushing leaves the worktree.',
      command: 'git push',
      createdAt: '2026-09-29T12:00:00.000Z',
    }
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ attention: [call, { ...call, id: 'a2', command: null, title: 'Fetch a page' }] })),
    })
    withServices(<Task />, client)
    await screen.findByText('Needs you')
    expect(screen.getByText(/1 of 2/)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /^Allow(?! all)/ }))
    await waitFor(() => expect(client.answer).toHaveBeenCalledWith({ attentionId: 'a1', decision: 'allow' }))
    await screen.findByText(/2 of 2/)
    await userEvent.click(screen.getByRole('radio', { name: /No, and say what to do instead/ }))
    await userEvent.type(screen.getByPlaceholderText('Say what to do instead'), 'Open a PR instead')
    await userEvent.click(screen.getByRole('button', { name: /^Deny/ }))
    await waitFor(() => expect(client.answer).toHaveBeenCalledWith({ attentionId: 'a2', decision: 'reject', reason: 'Open a PR instead' }))
  })

  it('opens with focus on a permission waiting, so Enter answers it and then the next', async () => {
    const call = (id: string) => ({
      id,
      kind: 'permission' as const,
      stuck: null,
      title: `Run ${id}`,
      reason: 'It asks.',
      command: id,
      createdAt: '2026-09-29T12:00:00.000Z',
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ attention: [call('a1'), call('a2')] })) })
    withServices(<Task />, client)
    await screen.findByText(/1 of 2/)
    await waitFor(() => expect(screen.getByRole('radio', { name: /Yes, this once/ })).toBe(document.activeElement))
    await userEvent.keyboard('{Enter}')
    await waitFor(() => expect(client.answer).toHaveBeenCalledWith({ attentionId: 'a1', decision: 'allow' }))
    await screen.findByText(/2 of 2/)
    await waitFor(() => expect(screen.getByRole('radio', { name: /Yes, this once/ })).toBe(document.activeElement))
    await userEvent.keyboard('{Enter}')
    await waitFor(() => expect(client.answer).toHaveBeenCalledWith({ attentionId: 'a2', decision: 'allow' }))
  })

  it('doesn’t take focus from the composer for a permission that comes while it is typed in', async () => {
    const call = {
      id: 'a1',
      kind: 'permission' as const,
      stuck: null,
      title: 'Run git push',
      reason: 'It asks.',
      command: 'git push',
      createdAt: '2026-09-29T12:00:00.000Z',
    }
    const getThread = vi.fn(async () => thread())
    const { client, emit } = fakeClient({ getThread })
    withServices(<Task />, client)
    const box = await screen.findByPlaceholderText(/^Tell .+ something$/)
    box.focus()
    getThread.mockImplementation(async () => thread({ attention: [call] }))
    act(() => emit(changed('attention_request', 'a1', 'th1')))
    await screen.findByText('Needs your permission')
    await act(async () => {})
    expect(box).toBe(document.activeElement)
  })

  it('doesn’t take focus back from the composer when a card remounts after a failed answer', async () => {
    const call = {
      id: 'a1',
      kind: 'permission' as const,
      stuck: null,
      title: 'Run git push',
      reason: 'It asks.',
      command: 'git push',
      createdAt: '2026-09-29T12:00:00.000Z',
    }
    let fail: (error: Error) => void = () => {}
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ attention: [call] })),
      answer: vi.fn(() => new Promise<never>((_, reject) => (fail = reject))),
    })
    withServices(<Task />, client)
    await waitFor(() => expect(screen.getByRole('radio', { name: /Yes, this once/ })).toBe(document.activeElement))
    await userEvent.keyboard('{Enter}')
    await waitFor(() => expect(client.answer).toHaveBeenCalledTimes(1))
    // The person moves on to the composer while the answer is out; then it fails and the card starts afresh.
    const box = await screen.findByPlaceholderText(/^Tell .+ something$/)
    box.focus()
    await act(async () => fail(new Error('offline')))
    await act(async () => {})
    await screen.findByText('Needs your permission')
    expect(box).toBe(document.activeElement)
    expect(client.answer).toHaveBeenCalledTimes(1)
  })

  it('keeps an answer as a rule by the scope the runtime offers, and offers no always it wouldn’t keep', async () => {
    const call = {
      id: 'a1',
      kind: 'permission' as const,
      stuck: null,
      title: 'Run git status',
      reason: "This project asks you before anything an agent does beyond the task's own files.",
      command: 'git status --short',
      createdAt: '2026-09-29T12:00:00.000Z',
      always: {
        command: 'git status --short',
        prefix: 'git status',
        kind: null,
        allow: ['exact', 'prefix'] as const,
        deny: ['exact'] as const,
      },
    }
    const held = {
      ...call,
      id: 'a2',
      reason: 'Deploying or publishing always asks.',
      command: 'make deploy',
      always: { command: 'make deploy', prefix: 'make deploy', kind: 'deploy' as const, allow: [], deny: ['kind'] as const },
    }
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ attention: [call, held] })) })
    withServices(<Task />, client)
    await screen.findByText('Needs you')
    await userEvent.click(screen.getByRole('radio', { name: /Yes, and always allow/ }))
    await userEvent.click(screen.getByRole('combobox', { name: 'What to always allow' }))
    await userEvent.click(await screen.findByRole('option', { name: 'commands starting “git status”' }))
    await userEvent.click(screen.getByRole('button', { name: /^Allow(?! all)/ }))
    await waitFor(() => expect(client.answer).toHaveBeenCalledWith({ attentionId: 'a1', decision: 'allow', always: 'prefix' }))
    // Held for the person by the always-ask list: never, by its kind, but no always allow.
    await screen.findByText(/2 of 2/)
    expect(screen.queryByRole('radio', { name: /Yes, and always allow/ })).toBeNull()
    await userEvent.click(screen.getByRole('radio', { name: /No, and never allow/ }))
    expect(screen.getByText('deploying and publishing')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /^Deny/ }))
    await waitFor(() => expect(client.answer).toHaveBeenCalledWith({ attentionId: 'a2', decision: 'reject', always: 'kind' }))
  })

  it('allows every call in the stack once with Allow all', async () => {
    const call = (id: string) => ({
      id,
      kind: 'permission' as const,
      stuck: null,
      title: `Run ${id}`,
      reason: 'It asks.',
      command: id,
      createdAt: '2026-09-29T12:00:00.000Z',
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ attention: [call('a1'), call('a2'), call('a3')] })) })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Allow all 3' }))
    await waitFor(() => expect(client.answer).toHaveBeenCalledTimes(3))
    expect(client.answer).toHaveBeenCalledWith({ attentionId: 'a3', decision: 'allow' })
  })

  it('makes calls answerable again when an answer of Allow all doesn’t go through', async () => {
    const call = (id: string) => ({
      id,
      kind: 'permission' as const,
      stuck: null,
      title: `Run ${id}`,
      reason: 'It asks.',
      command: id,
      createdAt: '2026-09-29T12:00:00.000Z',
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ attention: [call('a1'), call('a2')] })) })
    vi.mocked(client.answer).mockImplementation(async ({ attentionId }) => {
      if (attentionId === 'a2') throw new ApiError({ reason: 'SqlError', message: 'Althar couldn’t record that.' })
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Allow all 2' }))
    expect(await screen.findByText('Althar couldn’t record that.')).toBeTruthy()
    // The stack starts afresh with what still waits.
    expect(await screen.findByRole('button', { name: 'Allow all 2' })).toBeTruthy()
  })

  it('has what the person wrote with a no that didn’t go through in its card again', async () => {
    const call = {
      id: 'a1',
      kind: 'permission' as const,
      stuck: null,
      title: 'Run a1',
      reason: 'It asks.',
      command: 'a1',
      createdAt: '2026-09-29T12:00:00.000Z',
    }
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ attention: [call] })) })
    vi.mocked(client.answer).mockRejectedValueOnce(new ApiError({ reason: 'SqlError', message: 'Althar couldn’t record that.' }))
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('radio', { name: /No, and say/ }))
    await userEvent.type(screen.getByRole('textbox', { name: 'What to do instead' }), 'Use the snapshot{Enter}')
    expect(await screen.findByText('Althar couldn’t record that.')).toBeTruthy()
    expect(await screen.findByRole('textbox', { name: 'What to do instead' })).toHaveProperty('value', 'Use the snapshot')
  })

  it('says in a line under a turn what the project’s rules let through, and which rule', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [
            items.you('Check the tree'),
            items.tool({
              title: 'Run git status --short',
              toolKind: 'execute',
              command: 'git status --short',
              allowedBy: { pattern: 'git status', match: 'prefix' },
            }),
            items.says('Clean.'),
          ],
        }),
      ),
    })
    withServices(<Task />, client)
    const line = await screen.findByRole('button', { name: /Allowed 1 request/ })
    expect(line.textContent).toContain('by kestrel’s rules')
    await userEvent.click(line)
    expect(await screen.findByText('commands starting “git status”')).toBeTruthy()
  })

  it('shows a step that needs the person, and takes their answer: tell the lead, hand it on, or abandon it', async () => {
    const stuck = (overrides: Partial<StuckStep> = {}) => ({
      id: 'st1',
      kind: 'stuck' as const,
      title: '',
      reason: '',
      command: null,
      createdAt: '2026-09-29T12:00:00.000Z',
      stuck: {
        step: 'implement' as const,
        why: 'no_report' as const,
        detail: null,
        agentId: 'claude-code',
        round: 0,
        open: 0,
        ...overrides,
      },
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ attention: [stuck()] })) })
    const view = withServices(<Task />, client)
    expect(await screen.findByText('Claude Code stopped without saying whether the step is done.')).toBeTruthy()
    expect(screen.getByText('Reminded it to report')).toBeTruthy()
    expect(screen.getByText('Needs you')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Tell the lead' }))
    await userEvent.type(screen.getByRole('textbox', { name: 'What should it do instead?' }), 'Report it now.')
    await userEvent.click(screen.getByRole('button', { name: 'Send to the lead' }))
    await waitFor(() =>
      expect(client.answerStuck).toHaveBeenCalledWith({ attentionId: 'st1', answer: { kind: 'tell', note: 'Report it now.' } }),
    )

    // A review that couldn't start: another reviewer, or none.
    view.unmount()
    vi.mocked(client.getThread).mockImplementation(async () =>
      thread({ attention: [stuck({ step: 'review', why: 'failed_to_start', detail: 'It isn’t signed in.', agentId: 'codex' })] }),
    )
    const again = withServices(<Task />, client)
    expect(await screen.findByText("Codex couldn't start. It isn’t signed in.")).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Tell the lead' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Review with another model' }))
    // First: a model of another agent than the one that couldn't start.
    await userEvent.click(within(await screen.findByRole('menu', { name: 'Review with' })).getAllByRole('menuitem')[0]!)
    await waitFor(() =>
      expect(client.answerStuck).toHaveBeenCalledWith({
        attentionId: 'st1',
        answer: expect.objectContaining({ kind: 'retry', agentId: 'claude-code' }),
      }),
    )

    // Out of review rounds: accepted as it is.
    again.unmount()
    vi.mocked(client.getThread).mockImplementation(async () =>
      thread({ attention: [stuck({ step: 'review', why: 'round_limit', round: 3, open: 2 })] }),
    )
    withServices(<Task />, client)
    expect(await screen.findByText(/Reviewed 3 times; the last fixes weren't reviewed\. 2 findings open\./)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Accept it as it is' }))
    await waitFor(() => expect(client.answerStuck).toHaveBeenCalledWith({ attentionId: 'st1', answer: { kind: 'abandon' } }))
  })

  it('reports a stuck step with its task, from Report this, where the app can report', async () => {
    const stuckThread = thread({
      attention: [
        {
          id: 'st1',
          kind: 'stuck' as const,
          title: '',
          reason: '',
          command: null,
          createdAt: '2026-09-29T12:00:00.000Z',
          stuck: { step: 'implement' as const, why: 'session_ended' as const, detail: null, agentId: 'claude-code', round: 0, open: 0 },
        },
      ],
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => stuckThread) })
    const reportProblem = vi.fn()
    withServices(<Task />, client, fakeHost({ reportProblem }))
    await userEvent.click(await screen.findByRole('button', { name: 'Report this' }))
    expect(reportProblem).toHaveBeenCalledWith({
      kind: 'failed',
      taskId: stuckThread.task.id,
      projectId: stuckThread.project.id,
      threadId: stuckThread.threadId,
      what: 'the stuck Implement step',
    })
    // It answers nothing: the step still waits on the person.
    expect(client.answerStuck).not.toHaveBeenCalled()
  })

  it('offers no Report this where the app can’t report', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          attention: [
            {
              id: 'st1',
              kind: 'stuck' as const,
              title: '',
              reason: '',
              command: null,
              createdAt: '2026-09-29T12:00:00.000Z',
              stuck: { step: 'implement' as const, why: 'session_ended' as const, detail: null, agentId: 'claude-code', round: 0, open: 0 },
            },
          ],
        }),
      ),
    })
    withServices(<Task />, client)
    expect(await screen.findByText(/^Claude Code closed before finishing the step\./)).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Report this' })).toBeNull()
  })

  it('says why each step needed the person', () => {
    const at = (why: StuckStep['why'], detail: string | null = null, open = 0) =>
      stuckWords.what({ step: 'implement', why, detail, agentId: null, round: 3, open }, 'Codex')
    expect([at('session_ended'), at('restarted'), at('failed_to_start'), at('round_limit', null, 1), at('usage_limit')]).toEqual([
      'Codex closed before finishing the step.',
      'Althar stopped unexpectedly twice while this step ran.',
      "Codex couldn't start.",
      "Reviewed 3 times; the last fixes weren't reviewed. 1 finding open.",
      'Codex is out of usage.',
    ])
    // A review has no lead to tell: it advises the buttons it has.
    const inReview = (why: StuckStep['why']) =>
      stuckWords.what({ step: 'review', why, detail: null, agentId: null, round: 0, open: 0 }, 'Codex')
    expect([inReview('session_ended'), inReview('restarted'), inReview('refused')]).toEqual([
      'Codex closed before finishing the step.',
      'Althar stopped unexpectedly twice while this step ran.',
      'Codex refused to go on.',
    ])
    const back = '2026-09-29T14:00:00.000Z'
    expect(
      stuckWords.what(
        {
          step: 'implement',
          why: 'usage_limit',
          detail: null,
          agentId: null,
          round: 0,
          open: 0,
          limit: { accountId: null, resetsAt: back, choices: [] },
        },
        'Codex',
      ),
    ).toBe(`Codex is out of usage until ${clock(back)}.`)
    expect([at('stalled'), at('looping', 'npm test'), at('over_budget', '6 hours'), at('refused')]).toEqual([
      'Codex has gone quiet.',
      'Codex keeps getting the same result.',
      'Codex has worked on this step for 6 hours.',
      'Codex refused to go on.',
    ])
  })

  it('shows what Althar tried for a lead that went quiet, and has it told what to do rather than started again as it was', async () => {
    const quiet = {
      id: 'st7',
      kind: 'stuck' as const,
      title: 'Implement',
      reason: '',
      command: null,
      createdAt: '2026-09-29T12:00:00.000Z',
      stuck: {
        step: 'implement' as const,
        why: 'stalled' as const,
        detail: null,
        agentId: 'codex',
        round: 0,
        open: 0,
        tried: ['carried_on' as const, 'restarted' as const],
      },
    }
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ attention: [quiet] })) })
    withServices(<Task />, client)
    await screen.findByText('Codex has gone quiet.')
    expect(screen.getByText('Told it to carry on')).toBeTruthy()
    expect(screen.getByText('Started Codex again from the start')).toBeTruthy()
    // Althar started it again already: telling it what to do starts it with that.
    expect(screen.queryByRole('button', { name: 'Start Codex again' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Tell the lead' }))
    await userEvent.type(screen.getByRole('textbox', { name: 'What should it do instead?' }), 'Run the tests on their own.')
    await userEvent.click(screen.getByRole('button', { name: 'Send to the lead' }))
    await waitFor(() =>
      expect(client.answerStuck).toHaveBeenCalledWith({
        attentionId: 'st7',
        answer: { kind: 'tell', note: 'Run the tests on their own.' },
      }),
    )
  })

  it('starts a step Althar crashed on again, on its agent, as the person says, with no lead to tell', async () => {
    const restarted = {
      id: 'st8',
      kind: 'stuck' as const,
      title: 'Implement',
      reason: '',
      command: null,
      createdAt: '2026-09-29T12:00:00.000Z',
      stuck: { step: 'implement' as const, why: 'restarted' as const, detail: null, agentId: 'codex', round: 0, open: 0 },
    }
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ attention: [restarted] })) })
    withServices(<Task />, client)
    await screen.findByText('Althar stopped unexpectedly twice while this step ran.')
    expect(screen.queryByRole('button', { name: 'Tell the lead' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Start Codex again' }))
    await waitFor(() =>
      expect(client.answerStuck).toHaveBeenCalledWith({ attentionId: 'st8', answer: { kind: 'retry', agentId: 'codex' } }),
    )
  })

  it('hands a step whose agent is out of usage on, or tries it again, and never tells it anything', async () => {
    const out = {
      id: 'st9',
      kind: 'stuck' as const,
      title: 'Implement',
      reason: '',
      command: null,
      createdAt: '2026-09-29T12:00:00.000Z',
      stuck: { step: 'implement' as const, why: 'usage_limit' as const, detail: null, agentId: 'codex', round: 0, open: 0 },
    }
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ attention: [out] })) })
    withServices(<Task />, client)
    await screen.findByText(/^Codex is out of usage\.$/)
    expect(screen.queryByRole('button', { name: 'Tell the lead' })).toBeNull()
    // Handing it on is offered to every model but the one that is out, and can be left again.
    await userEvent.click(screen.getByRole('button', { name: 'Continue with another model' }))
    const models = within(await screen.findByRole('menu', { name: 'Continue with' }))
    expect(models.queryByRole('menuitem', { name: /gpt-5\.2-codex/ })).toBeNull()
    await userEvent.keyboard('{Escape}')
    await userEvent.click(screen.getByRole('button', { name: 'Try Codex again' }))
    await waitFor(() =>
      expect(client.answerStuck).toHaveBeenCalledWith({ attentionId: 'st9', answer: { kind: 'retry', agentId: 'codex' } }),
    )
  })

  it('asks with the models that could take over a step a usage limit stopped, and moves it, waits for the reset, or tries again', async () => {
    const back = '2026-09-29T14:00:00.000Z'
    const limited = (resetsAt: string | null) => ({
      id: 'st10',
      kind: 'stuck' as const,
      title: 'Implement',
      reason: '',
      command: null,
      createdAt: '2026-09-29T12:00:00.000Z',
      stuck: {
        step: 'implement' as const,
        why: 'usage_limit' as const,
        detail: null,
        agentId: 'claude-code',
        round: 0,
        open: 0,
        limit: {
          accountId: 'acc_claude',
          resetsAt,
          choices: [
            { agentId: 'claude-code', accountId: 'acc_work', model: 'opus' },
            { agentId: 'codex', accountId: 'acc_codex', model: 'gpt-5.2' },
            { agentId: 'opencode', accountId: 'acc_opencode', model: null },
          ],
        } satisfies LimitCall,
      },
    })
    // As the accounts stand now: Claude Code's work account ran out since, Codex is paid per use, and OpenCode isn't signed in.
    const now: ReadonlyArray<AgentStatus> = agents.map((agent) =>
      agent.id === 'claude-code'
        ? {
            ...agent,
            accounts: [
              usual('acc_claude', 'signed_in'),
              { ...usual('acc_work', 'signed_in'), name: 'work', outUntil: isoAfter(20 * 3_600_000) },
            ],
          }
        : agent.id === 'codex'
          ? { ...agent, accounts: [{ ...usual('acc_codex', 'signed_in'), paidBy: 'key' as const }] }
          : agent,
    )
    // What the window first read of them is from before the work account ran out: the call reads them again.
    const before = now.map((agent) =>
      agent.id === 'claude-code' ? { ...agent, accounts: agent.accounts.map((account) => ({ ...account, outUntil: null })) } : agent,
    )
    const { client } = fakeClient({
      status: vi
        .fn()
        .mockResolvedValueOnce({ ...status, agents: before })
        .mockResolvedValue({ ...status, agents: now }),
      getThread: vi.fn(async () => thread({ attention: [limited(back)] })),
    })
    const view = withServices(<Task />, client)
    expect(await screen.findByText(new RegExp(`^Claude Code \\(main\\) is out of usage until ${clock(back)}\\.`))).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Tell the lead' })).toBeNull()
    // The first free one is offered; the one out since is there but can't be picked, and one signed out isn't there at all.
    await userEvent.click(await screen.findByRole('button', { name: 'Choose another model' }))
    const menu = await screen.findByRole('menu')
    const items = within(menu).getAllByRole('menuitemradio')
    expect(items).toHaveLength(2)
    expect(items[0]?.textContent).toContain('via Claude Code · work · out until')
    expect(items[0]?.getAttribute('aria-disabled')).toBe('true')
    expect(items[1]?.textContent).toContain('via Codex · paid per use')
    await userEvent.keyboard('{Escape}')
    await userEvent.click(screen.getByRole('button', { name: /^Continue with/ }))
    await waitFor(() =>
      expect(client.answerStuck).toHaveBeenCalledWith({
        attentionId: 'st10',
        answer: { kind: 'retry', agentId: 'codex', accountId: 'acc_codex', model: 'gpt-5.2' },
      }),
    )

    // Waiting for the reset, where it is known.
    view.unmount()
    const waiting = withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: `Wait until ${clock(back)}` }))
    await waitFor(() => expect(client.answerStuck).toHaveBeenLastCalledWith({ attentionId: 'st10', answer: { kind: 'wait' } }))

    // With no reset known there is nothing to wait for: the agent can be tried again.
    waiting.unmount()
    vi.mocked(client.getThread).mockImplementation(async () => thread({ attention: [limited(null)] }))
    withServices(<Task />, client)
    expect(await screen.findByText(/^Claude Code \(main\) is out of usage\.$/)).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Wait until/ })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Try Claude Code (main) again' }))
    await waitFor(() =>
      expect(client.answerStuck).toHaveBeenLastCalledWith({ attentionId: 'st10', answer: { kind: 'retry', agentId: 'claude-code' } }),
    )
  })

  it('offers the models that could carry on a step held for a usage limit, with why it waits, without asking', async () => {
    const back = isoAfter(24 * 3_600_000)
    const held = (step: 'implement' | 'review', why: 'nothing_free' | 'waits') =>
      thread({
        task: {
          ...thread().task,
          step,
          waits: {
            agentId: 'claude-code',
            until: back,
            accountId: 'acc_claude',
            why,
            choices: [{ agentId: 'codex', accountId: 'acc_codex', model: 'gpt-5.2' }],
          },
        },
      })
    const { client } = fakeClient({
      status: vi.fn(async () => ({
        ...status,
        agents: agents.map((agent) => (agent.id === 'codex' ? { ...agent, accounts: [usual('acc_codex', 'signed_in')] } : agent)),
      })),
      getThread: vi.fn(async () => held('implement', 'nothing_free')),
    })
    const view = withServices(<Task />, client)
    // It says what happened, why it waits, and that the person can move it, though nothing waits on them.
    expect(await screen.findByText(`Claude Code is out of usage until ${clock(back)}.`)).toBeTruthy()
    expect(screen.getByText(`The work waits: Claude Code is out of usage until ${clock(back)}`)).toBeTruthy()
    await userEvent.click(await screen.findByRole('button', { name: /^Continue with/ }))
    await waitFor(() =>
      expect(client.handOverHeld).toHaveBeenCalledWith({
        taskId: thread().task.id,
        agentId: 'codex',
        accountId: 'acc_codex',
        model: 'gpt-5.2',
      }),
    )

    // A review held as the project waits can be skipped; kept waiting, the card folds.
    view.unmount()
    vi.mocked(client.getThread).mockImplementation(async () => held('review', 'waits'))
    const review = withServices(<Task />, client)
    expect(await screen.findByText(`Claude Code is out of usage until ${clock(back)}.`)).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Skip the review' }))
    await waitFor(() => expect(client.skipReview).toHaveBeenCalledWith({ taskId: thread().task.id }))
    review.unmount()
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: `Wait until ${clock(back)}` }))
    expect(await screen.findByText(`Waiting until ${clock(back)}`)).toBeTruthy()
    expect(client.handOverHeld).toHaveBeenCalledOnce()
    // Still held, it can be moved on after all, in the same view.
    await userEvent.click(screen.getByRole('button', { name: 'Pick another model' }))
    await userEvent.click(await screen.findByRole('button', { name: /^Continue with/ }))
    await waitFor(() => expect(client.handOverHeld).toHaveBeenCalledTimes(2))
  })

  it('has a step held to move on again where moving it on didn’t go through', async () => {
    const waits = { agentId: 'claude-code', until: isoAfter(3_600_000), accountId: 'acc_claude', why: 'waits' as const, choices: [] }
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ task: { ...thread().task, step: 'review', waits } })),
      skipReview: vi.fn(async () => {
        throw new Error('Not now.')
      }),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Skip the review' }))
    await waitFor(() => expect(client.skipReview).toHaveBeenCalledOnce())
    expect(await screen.findByRole('button', { name: 'Skip the review' })).toBeTruthy()
  })

  it('reads the accounts again at the reset of one out of usage, so it can be picked then', async () => {
    const until = isoAfter(60_000)
    // Codex is out until a minute from now, as the runtime says each time it is asked; when it was asked is kept.
    const asked: Array<number> = []
    const at = () => {
      asked.push(Date.now())
      return agents.map((agent) =>
        agent.id === 'codex'
          ? { ...agent, accounts: [{ ...usual('acc_codex', 'signed_in'), outUntil: Date.now() < Date.parse(until) ? until : null }] }
          : agent,
      )
    }
    const call = {
      id: 'st11',
      kind: 'stuck' as const,
      title: 'Implement',
      reason: '',
      command: null,
      createdAt: '2026-09-29T12:00:00.000Z',
      stuck: {
        step: 'implement' as const,
        why: 'usage_limit' as const,
        detail: null,
        agentId: 'claude-code',
        round: 0,
        open: 0,
        limit: { accountId: 'acc_claude', resetsAt: null, choices: [{ agentId: 'codex', accountId: 'acc_codex', model: null }] },
      },
    }
    const { client } = fakeClient({
      status: vi.fn(async () => ({ ...status, agents: at() })),
      getThread: vi.fn(async () => thread({ attention: [call] })),
    })
    // On the test's clock, which the test moves past the reset: with the reset a moment away on the machine's own, a first
    // read slower than that moment never saw Codex out.
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      withServices(<Task />, client)
      expect(await screen.findByText('No other model is free now.')).toBeTruthy()
      // Past its reset, and the second after it, the accounts are read again, and Codex can be picked.
      await act(() => vi.advanceTimersByTimeAsync(61_000))
      expect(await screen.findByRole('button', { name: /^Continue with/ })).toBeTruthy()
      expect(asked.some((when) => when >= Date.parse(until))).toBe(true)
    } finally {
      vi.useRealTimers()
    }
  })

  it('starts the lead picked when the person says something to a task none is working on, with that as its first turn', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ session: null, task: { ...thread().task, phase: 'stopped', actions: ['abandon'] } })),
    })
    withServices(<Task />, client)
    expect(await screen.findByText('Stopped')).toBeTruthy()
    // No button to start one that has nothing to do: saying something starts it.
    expect(screen.queryByRole('button', { name: 'Start the lead' })).toBeNull()
    // Nothing to stop; its folder still opens, in the editor files open in.
    await userEvent.click(screen.getByRole('button', { name: 'More for this task' }))
    expect(screen.queryByRole('menuitem', { name: /Stop the task/ })).toBeNull()
    await userEvent.click(await screen.findByRole('menuitem', { name: /Open in Zed/ }))
    expect(client.openInEditor).toHaveBeenCalledWith({ taskId: 't1', editor: 'zed' })
    await userEvent.click(await screen.findByRole('button', { name: 'Lead: gpt-5.2-codex Medium' }))
    await userEvent.click(await screen.findByRole('radio', { name: /Claude Code default/ }))
    await userEvent.type(screen.getByRole('textbox', { name: 'Tell Claude Code something' }), 'Carry on with the retry.{Enter}')
    await waitFor(() => expect(client.startSession).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'claude-code', model: 'default' }))
    expect(client.send).toHaveBeenCalledWith({ threadId: 'th1', body: 'Carry on with the retry.', disposition: 'after_current' })
    // Queued before the lead starts, so it reads it in its first turn.
    expect(vi.mocked(client.send).mock.invocationCallOrder[0]).toBeLessThan(vi.mocked(client.startSession).mock.invocationCallOrder[0] ?? 0)
  })

  it('uses the picked agent for a stale session summary and queues the note before starting it', async () => {
    const base = thread()
    const stale = thread({
      session: base.session === null ? null : { ...base.session, held: false },
      task: { ...base.task, phase: 'stopped', actions: ['abandon'], lead: { agentId: 'codex', model: 'gpt-5.2-codex', account: null } },
    })
    const { client } = fakeClient({ getThread: vi.fn(async () => stale) })
    withServices(<Task />, client, fakeHost({ attach: vi.fn(async () => null) }))
    await waitFor(() => expect(client.status).toHaveBeenCalled())
    expect(await screen.findByText('Stopped')).toBeTruthy()
    const box = await screen.findByRole('textbox', { name: 'Tell Codex something' })
    fireEvent.drop(box, { dataTransfer: { types: ['Files'], files: [new File([PNG], 'shot.png', { type: 'image/png' })] } })
    expect(await screen.findByText('Codex doesn’t take images.')).toBeTruthy()
    expect(screen.queryByRole('img', { name: 'shot.png' })).toBeNull()
    await userEvent.type(box, 'Carry on{Enter}')
    await waitFor(() => expect(client.startSession).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'codex', model: 'gpt-5.2-codex' }))
    expect(client.send).toHaveBeenCalledWith({ threadId: 'th1', body: 'Carry on', disposition: 'after_current' })
    expect(vi.mocked(client.send).mock.invocationCallOrder[0]).toBeLessThan(vi.mocked(client.startSession).mock.invocationCallOrder[0] ?? 0)
  })

  it('shows text as it streams; has a changed item as the store reads it, and reads the head alone for anything else', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      const first = thread()
      const { client, emit, watching } = fakeClient({ getThread: vi.fn(async () => first) })
      withServices(<Task />, client)
      await screen.findByText('it')
      // The window watches once, for every screen.
      expect(watching).toHaveLength(1)
      act(() => emit(streamed('reply', 'Found it, and a second call.')))
      act(() => emit(streamed('reply', 'Not this thread', 'other')))
      await screen.findByText('Found it, and a second call.')
      // How full the lead's context is shows in the composer as it says, for this thread only.
      expect(screen.queryByRole('button', { name: /^Context/ })).toBeNull()
      act(() => emit({ _tag: 'Context', threadId: 'other', used: 190_000, size: 200_000 }))
      act(() => emit({ _tag: 'Context', threadId: 'th1', used: 50_000, size: 200_000 }))
      expect(await screen.findByRole('button', { name: 'Context 25% used' })).toBeTruthy()

      // Its reply finished and a new line said, then its session stopped: the workspace's items as the store reads them, and a
      // head that holds none.
      const said = [
        ...first.items.map((item) =>
          item.id === 'reply' ? items.says('Found it, and a second call. Done.', 'claude-code', 'reply') : item,
        ),
        items.says('A new line.', 'codex', 'fresh'),
      ]
      const stopped = { ...first, task: { ...first.task, phase: 'stopped' as const }, attention: [], session: null }
      vi.mocked(client.getThread).mockImplementation(async ({ limit }) => ({ ...stopped, items: limit === 0 ? [] : said }))
      const heads = headReads(client)
      act(() => {
        emit(changed('thread_item', 'reply'))
        emit(changed('thread_item', 'reply'))
        emit(changed('thread_item', 'fresh'))
        emit(changed('thread_item', 'x', 'th9'))
        emit(changed('provider_session', 's1'))
      })
      await act(() => vi.advanceTimersByTimeAsync(100))
      await screen.findByText('Found it, and a second call. Done.')
      await screen.findByText('A new line.')
      // The screen reads no item itself, and its head once for the rest, without items; the items it has stay.
      expect(client.getThreadItem).not.toHaveBeenCalled()
      expect(headReads(client)).toBe(heads + 1)
      await screen.findByText('Stopped')
      expect(screen.getByText('Carrying on.')).toBeTruthy()
    } finally {
      vi.useRealTimers()
    }
  })

  it('shows a command over several lines on one, and all of it when its row opens', async () => {
    const script = "python3 - <<'EOF'\nprint('hi')\nEOF"
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread({ items: [items.tool({ title: 'python3', toolKind: 'execute', command: script })] })),
    })
    withServices(<Task />, client)
    // A round that said nothing is its line alone, with who worked.
    await userEvent.click(await screen.findByRole('button', { name: /worked 0s/ }))
    await userEvent.click(await screen.findByText("python3 - <<'EOF' …"))
    // Opened, the row shows it whole, each line under its start.
    expect(await screen.findByText(/<<'EOF' print\('hi'\) EOF/)).toBeTruthy()
  })

  it('opens a long one-line command too, since its row clips it', async () => {
    const pipeline = `python3 -c "import json,sys; print(json.load(sys.stdin)['name'])" < package.json | tr a-z A-Z | tee out.txt`
    const short = 'bun test'
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [
            items.tool({ title: 'python3', toolKind: 'execute', command: pipeline }),
            items.tool({ title: 'bun', toolKind: 'execute', command: short }),
          ],
        }),
      ),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: /worked 0s/ }))
    const row = (await screen.findByText(pipeline)).closest('button')
    if (row === null) throw new Error('the row doesn’t open')
    await userEvent.click(row)
    // Opened, the row shows it whole, wrapping, rather than over a copy of it.
    expect(row.getAttribute('aria-expanded')).toBe('true')
    expect(screen.queryByRole('figure')).toBeNull()
    // A short one has nothing more to show, so its row doesn't open.
    expect(screen.getByText(short).closest('button')).toBeNull()
  })

  it("folds the lead's work under what its report says, and the reviewer says what it found in its own voice", async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        thread({
          items: [
            items.tool({ title: 'Edit checkout.ts', toolKind: 'edit' }),
            items.step({ summary: 'Added the retry, and a test.' }),
            items.step({
              step: 'review',
              verdict: 'changes_requested',
              summary: 'One thing to fix.',
              agentId: 'codex',
              findings: [
                { severity: 'major', file: 'src/checkout.ts', line: 12, claim: 'The retry never stops.' },
                { severity: 'nit', file: 'README.md', line: null, claim: 'A typo.' },
                { severity: 'minor', file: null, line: null, claim: 'Name it better.' },
              ],
            }),
            items.step({ step: 'settle', summary: 'Capped the retries at three.' }),
            items.step({ step: 'review', round: 1, verdict: 'pass', summary: '', agentId: 'mystery' }),
          ],
        }),
      ),
    })
    withServices(<Task />, client)
    expect(await screen.findByText('Added the retry, and a test.')).toBeTruthy()
    expect(screen.queryByText('Edit checkout.ts')).toBeNull()
    expect(screen.getByRole('button', { name: /^Worked/ })).toBeTruthy()
    expect(screen.getByText('Capped the retries at three.')).toBeTruthy()
    // Each review is a line, its verdict in it, the lead's latest handoff open under them; opened, the reviewer says what it
    // found in its own voice: each finding how much it matters, where, and what; then what it said.
    expect(screen.queryByText('The retry never stops.')).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: /^Review.*3 findings/ }))
    await userEvent.click(screen.getByRole('button', { name: /^Review.*Passed/ }))
    expect(screen.queryByText('Needs changes: 3 findings.')).toBeNull()
    expect(screen.getByText('The retry never stops.')).toBeTruthy()
    expect(screen.getByTitle('src/checkout.ts:12').textContent).toBe('checkout.ts:12')
    expect(screen.getByText('README.md')).toBeTruthy()
    expect(screen.getByText('One thing to fix.')).toBeTruthy()
    // A finding opens in the code, where it is now.
    await userEvent.click(screen.getByRole('button', { name: /The retry never stops\./ }))
    expect(await screen.findByRole('dialog', { name: 'Changes' })).toBeTruthy()
    expect(client.getTaskFindings).toHaveBeenCalledWith({ taskId: 't1', review: expect.any(String) })
  })

  it('shows earlier items when asked', async () => {
    const newest = thread({ items: [items.says('The newest.', 'claude-code', 'newest')], earlier: true })
    const { client } = fakeClient({
      getThread: vi.fn(async ({ before }: { before?: number }) =>
        before === undefined ? newest : { ...newest, items: [items.says('An earlier one.', 'claude-code', 'earlier')], earlier: false },
      ),
    })
    if (vi.isMockFunction(window.getComputedStyle)) vi.mocked(window.getComputedStyle).mockRestore()
    const computed = window.getComputedStyle
    vi.spyOn(window, 'getComputedStyle').mockImplementation((element) => {
      const style = computed(element)
      Object.defineProperty(style, 'overflowY', {
        value: element.classList.contains('scroll') || element.getAttribute('class')?.includes('scroll_') ? 'auto' : 'visible',
        configurable: true,
      })
      return style
    })
    withServices(<Task />, client)
    await screen.findByText('The newest.')
    scrollEarlier()
    await screen.findByText('An earlier one.')
    // A page as the store reads one, from the oldest it holds, as many as a thread's read gives.
    expect(client.getThread).toHaveBeenLastCalledWith({ threadId: 'th1', before: newest.items[0]?.sequence, limit: PAGE })
    expect(screen.queryByText('Loading…')).toBeNull()
  })

  it('says what went wrong, and lets it go', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread()),
      setModel: vi.fn(async () =>
        Promise.reject(
          new ApiError({ reason: 'ModelUnchanged', message: "Claude Code is still on its old model. The agent doesn't offer sonnet." }),
        ),
      ),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(screen.getByRole('button', { name: /All models/ }))
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Use Claude Sonnet' }))
    await screen.findByText(/still on its old model/)
    await userEvent.click(screen.getByRole('button', { name: 'Dismiss' }))
    expect(screen.queryByText(/still on its old model/)).toBeNull()
  })

  it('shows the model picked at once, before the agent has taken it, in the picker and the header', async () => {
    const steps = [
      { key: 'implement' as const, agentId: 'claude-code', model: null, skipped: false },
      { key: 'review' as const, agentId: 'codex', model: null, skipped: false },
    ]
    const base = thread()
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({ ...base, task: { ...base.task, steps, step: 'review', startedAt: new Date().toISOString() } })),
      // The runtime takes its time: nothing answers.
      setModel: vi.fn(() => new Promise<void>(() => {})),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(screen.getByRole('button', { name: /All models/ }))
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Use Claude Sonnet' }))
    // Asked, not answered, and already what the picker says.
    await waitFor(() => expect(client.setModel).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'claude-code', model: 'sonnet' }))
    expect(screen.getByRole('button', { name: /^Lead: Claude Sonnet/ })).toBeTruthy()
    // The header says the same, of the work the lead does.
    const standing = screen.getByText('Reviewing').parentElement
    if (standing === null) throw new Error('Where it stands has no element of its own')
    act(() => standing.focus())
    expect((await screen.findByRole('tooltip')).textContent).toMatch(/Implement.*Claude Sonnet/)
  })

  it('keeps the latest pick shown while an earlier one ends, and sends a pick back to the model it is on', async () => {
    const base = thread()
    // What the runtime holds for the lead's next turn, once it has taken the first pick.
    let held = base.session
    const ends: Array<() => void> = []
    const { client } = fakeClient({
      getThread: vi.fn(async () => ({ ...base, session: held })),
      setModel: vi.fn(() => new Promise<void>((resolve) => ends.push(resolve))),
    })
    withServices(<Task />, client)
    const pickFromDialog = async (name: string) => {
      await userEvent.click(await screen.findByRole('button', { name: /^Lead: / }))
      await userEvent.click(screen.getByRole('button', { name: /All models/ }))
      await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name }))
    }
    await pickFromDialog('Use Claude Sonnet')
    await waitFor(() => expect(client.setModel).toHaveBeenCalledTimes(1))
    held = { ...base.session!, nextLead: { agentId: 'claude-code', model: 'sonnet', effort: null } }
    // Back to what the lead is on, while the first is still being taken: it is sent, since the runtime holds the first.
    await pickFromDialog('Use Claude Opus')
    await waitFor(() => expect(client.setModel).toHaveBeenLastCalledWith({ threadId: 'th1', agentId: 'claude-code', model: 'opus' }))
    expect(screen.getByRole('button', { name: /^Lead: Claude Opus/ })).toBeTruthy()
    // The first one ends, out of order: the second is still what the picker says.
    await act(async () => ends[0]!())
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(screen.getByRole('button', { name: /^Lead: Claude Opus/ })).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Lead: Claude Sonnet/ })).toBeNull()
  })

  it('shows what the runtime has taken for the lead’s next turn, in the picker, until the agent has it', async () => {
    const base = thread()
    const taken = { ...base, session: { ...base.session!, nextLead: { agentId: 'claude-code', model: 'sonnet', effort: 'low' } } }
    const { client } = fakeClient({ getThread: vi.fn(async () => taken) })
    withServices(<Task />, client)
    expect(await screen.findByRole('button', { name: 'Lead: Claude Sonnet Low' })).toBeTruthy()
  })

  it('says whose place a lead a usage limit handed the task to holds, until when, and puts that one back when pressed', async () => {
    const base = thread()
    const until = isoAfter(2 * 60 * 60 * 1000)
    const standing = {
      ...base,
      session: { ...base.session!, standsIn: { agentId: 'codex', model: 'gpt-5.2-codex', effort: null, until } },
    }
    const { client } = fakeClient({ getThread: vi.fn(async () => standing) })
    withServices(<Task />, client)
    const chip = await screen.findByRole('button', { name: 'For gpt-5.2-codex' })
    act(() => chip.focus())
    expect((await screen.findByRole('tooltip')).textContent).toBe(
      `gpt-5.2-codex ran out of usage and leads again at ${clock(until)}. Press to put it back now.`,
    )
    // Pressed, the lead the task was given is picked again, at once, to take over with what is said next.
    await userEvent.click(chip)
    expect(screen.getByRole('button', { name: /^Lead: gpt-5\.2-codex/ })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'For gpt-5.2-codex' })).toBeNull()
  })

  it('goes back to the model it was on, and says why, where the agent won’t take the pick', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => thread()),
      setModel: vi.fn(async () =>
        Promise.reject(
          new ApiError({ reason: 'ModelUnchanged', message: "Claude Code is still on its old model. The agent doesn't offer sonnet." }),
        ),
      ),
    })
    withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(screen.getByRole('button', { name: /All models/ }))
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Use Claude Sonnet' }))
    expect(await screen.findByText(/still on its old model/)).toBeTruthy()
    // Said in a line, and the picker is on what it was.
    await waitFor(() => expect(screen.getByRole('button', { name: 'Lead: Claude Opus High' })).toBeTruthy())
    expect(screen.queryByRole('button', { name: /^Lead: Claude Sonnet/ })).toBeNull()
  })

  it('waits for its thread, and says when it cannot have it', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => Promise.reject(new ApiError({ reason: 'NotFound', message: "That task isn't there any more." }))),
      status: vi.fn(async () => Promise.reject(new Error('The port closed'))),
    })
    withServices(<Task />, client)
    expect((await screen.findAllByText(/That task isn't there any more.|didn't answer/)).length).toBeGreaterThan(0)
  })

  it('reads nothing earlier when it has nothing yet', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ items: [], earlier: true })) })
    if (vi.isMockFunction(window.getComputedStyle)) vi.mocked(window.getComputedStyle).mockRestore()
    const computed = window.getComputedStyle
    vi.spyOn(window, 'getComputedStyle').mockImplementation((element) => {
      const style = computed(element)
      Object.defineProperty(style, 'overflowY', {
        value: element.classList.contains('scroll') || element.getAttribute('class')?.includes('scroll_') ? 'auto' : 'visible',
        configurable: true,
      })
      return style
    })
    withServices(<Task />, client)
    await waitFor(() => expect(document.querySelector('section[data-arrivals]')).not.toBeNull())
    scrollEarlier()
    // Only the thread, and what it changed as it opened: no page before nothing.
    expect(vi.mocked(client.getThread).mock.calls.filter(([read]) => read.before !== undefined)).toEqual([])
  })

  it('says where it stands', () => {
    const base = snapshot()
    expect(statusOf(base)).toEqual({ status: TaskStatus.Running, state: 'Idle' })
    // A step held for a usage limit says whom it waits for, and until when.
    const until = '2026-10-03T15:40:00.000Z'
    expect(
      statusOf({ ...base, task: { ...base.task, waits: { agentId: 'codex', until } } }, (id) => (id === 'codex' ? 'Codex' : id)),
    ).toEqual({
      status: TaskStatus.Paused,
      state: `The work waits: Codex is out of usage until ${clock(until)}`,
    })
    // One waiting for a free agent says how many are busy, of how many this Mac runs at once; past that, how many are busy and how many run at a time.
    expect(statusOf({ ...base, task: { ...base.task, queued: { busy: 4, atOnce: 4 } } })).toEqual({
      status: TaskStatus.Queued,
      state: 'Waiting · 4 agents busy',
    })
    expect(statusOf({ ...base, task: { ...base.task, queued: { busy: 6, atOnce: 2 } } }).state).toBe('Waiting · 6 agents busy, 2 at a time')
    expect(statusOf(running())).toEqual({ status: TaskStatus.Running, state: 'Working' })
    // Under way with no session yet, between agents or on its way, as its card on the board says: working, not stopped.
    expect(statusOf({ ...base, session: null })).toEqual({ status: TaskStatus.Running, state: 'Working' })
    // Its lead's session starting, as it does for a merged task given something to fix: the agent is on its way, not gone.
    expect(statusOf({ ...base, session: { ...base.session!, state: 'starting', held: false, turnRunning: false } })).toEqual({
      status: TaskStatus.Running,
      state: 'Working',
    })
    // Asked, before its lead is back: under way, following up, whether its folder or its session is away.
    expect(statusOf({ ...base, session: null, task: { ...base.task, phase: 'running', step: 'implement', followUp: true } })).toEqual({
      status: TaskStatus.Running,
      state: 'Following up',
    })
    // Stopped as its card is, its lead's session kept or not: never idle, and what stopped it where something says, as the board does.
    expect(statusOf({ ...base, task: { ...base.task, phase: 'stopped' } })).toEqual({ status: TaskStatus.Stopped, state: 'Stopped' })
    expect(
      statusOf({ ...base, task: { ...base.task, phase: 'stopped', stopped: { by: 'interrupted', at: '2026-10-29T18:00:00.000Z' } } }),
    ).toEqual({ status: TaskStatus.Stopped, state: 'Stopped', why: 'Stopped when you interrupted it' })
    // Its pull request ready to merge as it is, said beside the word: it can be accepted all the same.
    expect(statusOf({ ...base, task: { ...base.task, phase: 'stopped', mergeable: true, stopped: { by: 'althar', at: null } } })).toEqual({
      status: TaskStatus.Stopped,
      state: 'Stopped, ready to merge',
      why: 'Stopped by Althar',
    })
    // Ready, accepting it is the person's, in its card's words; settled, it is done.
    expect(statusOf({ ...base, task: { ...base.task, phase: 'ready' } })).toEqual({ status: TaskStatus.Yours, state: 'Ready to accept' })
    expect(statusOf({ ...base, task: { ...base.task, phase: 'settled' } })).toEqual({ status: TaskStatus.Done, state: 'Done' })
    // Abandoned, it says so.
    expect(statusOf({ ...base, task: { ...base.task, phase: 'settled', state: 'abandoned' } })).toEqual({
      status: TaskStatus.Done,
      state: 'Abandoned',
    })
    // Ready as its card on the board is, whatever its lead's session says: a turn running makes its card running first (`taskStatusOf`).
    expect(statusOf({ ...running(), task: { ...base.task, phase: 'ready' } })).toEqual({
      status: TaskStatus.Yours,
      state: 'Ready to accept',
    })
    expect(
      statusOf({
        ...base,
        attention: [{ id: 'a', kind: 'permission', title: 't', reason: 'r', command: null, stuck: null, createdAt: '' }],
      }).state,
    ).toBe('Needs you')
    // Resolving a conflict is work under way, though its lead's turn is over; once it hands the conflict back, it needs the person.
    expect(statusOf({ ...base, task: { ...base.task, phase: 'running', step: 'conflict' } })).toEqual({
      status: TaskStatus.Running,
      state: 'Resolving a conflict',
    })
    expect(statusOf({ ...base, task: { ...base.task, phase: 'running', step: 'checks' } }).state).toBe('Fixing the checks')
    expect(statusOf({ ...base, task: { ...base.task, phase: 'ready', handedBack: 'The lead couldn’t resolve the conflict.' } })).toEqual({
      status: TaskStatus.Yours,
      state: 'Merge conflict',
    })
    // On a step, it says what it does there: while its lead works, and while another agent reviews.
    expect(statusOf({ ...running(), task: { ...base.task, step: 'implement' } }).state).toBe('Implementing')
    expect(statusOf({ ...base, task: { ...base.task, step: 'settle' } })).toEqual({
      status: TaskStatus.Running,
      state: 'Settling the review',
    })
  })

  it('says how long the step it is on has run, only while it runs', () => {
    const base = snapshot()
    const at = (minutes: number) => new Date(Date.UTC(2026, 9, 7, 9, minutes)).toISOString()
    const on = (step: string, phase: ThreadSnapshot['task']['phase'] = 'running') => ({
      ...base,
      task: { ...base.task, phase, step, stepAt: at(0) },
    })
    expect(tookOf(on('implement'), at(6))).toBe('6m')
    expect(tookOf(on('review'), at(4))).toBe('4m')
    expect(tookOf(base, at(6))).toBeNull()
    // Ready or stopped, nothing runs: its header has nothing more to say than where it stands.
    expect(tookOf(on('review', 'ready'), at(6))).toBeNull()
    expect(tookOf(on('implement', 'stopped'), at(6))).toBeNull()
  })

  it('names who does each step of its plan: the work its lead, each review the agent the plan names', () => {
    const base = snapshot()
    const steps = [
      { key: 'implement' as const, agentId: 'codex', model: 'gpt-5.2-codex', skipped: false },
      { key: 'review' as const, agentId: 'claude-code', model: 'opus', skipped: true },
      { key: 'review' as const, agentId: 'codex', model: 'gpt-5.2-codex', skipped: false },
    ]
    const named = (agentId: string, model: string | null) => `${agentId}/${model ?? ''}`
    const reviewing = { ...base, task: { ...base.task, steps, step: 'review' } }
    // A skipped step has no bar and no line; the work is its lead's, even where another agent took it over.
    expect(stepsOf(reviewing, 'Claude Opus', named)).toEqual([
      { label: 'Implement', state: TrackStep.Done, who: 'Claude Opus' },
      { label: 'Review', state: TrackStep.Now, who: 'codex/gpt-5.2-codex' },
    ])
    expect(stepsOf({ ...base, task: { ...base.task, steps: [] } }, 'Claude Opus', named)).toEqual([])
  })

  it('says how long it has run, until it stopped', () => {
    const base = snapshot()
    const at = (minutes: number) => new Date(Date.UTC(2026, 9, 7, 9, minutes)).toISOString()
    const task = { ...base.task, startedAt: at(0) }
    expect(elapsedOf(base, at(30))).toBeNull()
    // Under way, until now.
    expect(elapsedOf({ ...base, task }, at(6))).toBe('6m')
    // Ready, until its last step reported; stopped, until the last thing said; settled, until it settled.
    const said = { ...items.says('Done.'), createdAt: at(50) }
    const reported = { ...items.step({ step: 'review' }), createdAt: at(40) }
    expect(elapsedOf({ ...base, task: { ...task, phase: 'ready' }, items: [reported, said] }, at(59))).toBe('40m')
    expect(elapsedOf({ ...base, task: { ...task, phase: 'stopped' }, items: [reported, said] }, at(59))).toBe('50m')
    expect(elapsedOf({ ...base, task: { ...task, phase: 'settled', settledAt: at(20) } }, at(59))).toBe('20m')
  })
})

describe('a task’s outputs before it has made anything', () => {
  const at = (task: Partial<ThreadSnapshot['task']>, more: Partial<ThreadSnapshot> = {}) => {
    const base = snapshot()
    return snapshot({ ...more, task: { ...base.task, worktree: '/w/kestrel', ...task } })
  }

  it('says what is true by how the task stands', () => {
    const working = noOutputsOf(at({ phase: 'running' }, { session: { ...snapshot().session!, turnRunning: true } }), 'Claude Opus 5')
    expect([working.title, working.note, working.working]).toEqual([
      'Nothing changed yet',
      'What Claude Opus 5 changes shows here as it goes.',
      true,
    ])
    expect(noOutputsOf(at({ phase: 'planned' }), 'Claude Opus 5').note).toBe(
      'It starts when its plan does. What its lead changes shows here.',
    )
    expect(noOutputsOf(at({ phase: 'stopped' }, { session: null }), 'Claude Opus 5').note).toBe(
      'Claude Opus 5 stopped before changing anything. Tell it to carry on in the conversation.',
    )
    const ended = noOutputsOf(at({ phase: 'settled' }, { session: null }), 'Claude Opus 5')
    expect([ended.title, ended.note, ended.working]).toEqual([
      'Nothing changed',
      'It ended without changing a file. What it found is in the conversation.',
      false,
    ])
  })

  it('lists the files its lead has looked at, the latest first, each once, and only the task’s', () => {
    const looked = lookedOf(
      at(
        {},
        {
          items: [
            items.tool({ locations: [{ path: '/w/kestrel/README.md' }] }),
            items.tool({ locations: [{ path: '/w/kestrel/src/checkout.ts' }, { path: '/Users/me/.codex/memories/MEMORY.md' }] }),
            items.says('Looking.'),
            items.tool({ toolKind: 'execute', command: "nl -ba src/retry.ts | sed -n '1,40p'; cat ../elsewhere.md" }),
            items.tool({ locations: [{ path: '/w/kestrel/README.md' }] }),
            // Out of the folder by way of it: not the task's.
            items.tool({ locations: [{ path: '/w/kestrel/../private.txt' }] }),
            items.tool({ toolKind: 'execute', command: 'cat src/../../outside.md ./src/./a.ts' }),
          ],
        },
      ),
    )
    expect(looked).toEqual(['src/a.ts', 'README.md', 'src/retry.ts', 'src/checkout.ts'])
    // Before its folder is made, a path can't be said to be the task's.
    const homeless = at({ worktree: null }, { items: [items.tool({ locations: [{ path: '/w/kestrel/README.md' }] })] })
    expect(lookedOf(homeless)).toEqual([])
  })

  it('reads the files a shell command looks at, as agents run them, and nothing from anything else', () => {
    // As Codex and Claude Code ran them in a real profile.
    expect(readsOf(`/bin/zsh -lc "nl -ba src/scenes/menu.ts | sed -n '1,110p'; nl -ba src/scenes/hall.ts | sed -n '140,205p'"`)).toEqual([
      'src/scenes/menu.ts',
      'src/scenes/hall.ts',
    ])
    expect(readsOf('cat src/content/identities.ts src/ui/together.ts; wc -l index.html hall.html; ls; cat package.json')).toEqual([
      'src/content/identities.ts',
      'src/ui/together.ts',
      'index.html',
      'hall.html',
      'package.json',
    ])
    expect(readsOf("sed -n '1,5p;24,36p' /Users/me/.codex/memories/MEMORY.md")).toEqual(['/Users/me/.codex/memories/MEMORY.md'])
    expect(readsOf('head -n 20 src/a.ts && tail -n 5 src/b.ts')).toEqual(['src/a.ts', 'src/b.ts'])
    expect(readsOf("sed -e 's/a/b/' src/c.ts")).toEqual(['src/c.ts'])
    // An option's value isn't a file; a file under the folder is the task's.
    expect(readsOf('bat -r 1:40 src/x.ts && nl -w 3 ./src/y.ts || tail -n 5 ../outside.ts')).toEqual([
      'src/x.ts',
      './src/y.ts',
      '../outside.ts',
    ])
    expect(readsOf("sed --in-place 's/a/b/' src/c.ts")).toEqual([])
    // A redirect's file isn't read; after a cd, a relative path is from somewhere else.
    expect(readsOf('cat a.ts > copied.ts; head -n 3 b.ts 2> err.log')).toEqual(['a.ts', 'b.ts'])
    expect(readsOf('cat x.ts; cd /outside && cat private.txt /w/kestrel/c.ts')).toEqual(['x.ts', '/w/kestrel/c.ts'])
    // A name with a space, quoted; a line ended with a separator.
    expect(readsOf('cat "docs/read me.md";')).toEqual(['docs/read me.md'])
    // Edited in place, it is written, not read.
    expect(readsOf("sed -i '' 's#http://localhost#http://127.0.0.1#' check.mjs")).toEqual([])
    expect(readsOf('git status --short; npm run build; grep -rn "x" src | head -40; cat src/*.ts; cat $f')).toEqual([])
  })
})

describe('the face a task opens on', () => {
  const file: ChangedFile = { path: 'src/a.ts', from: null, status: 'modified', add: 1, del: 0, binary: false, uncommitted: false }
  const base = snapshot()
  const of = (task: Partial<ThreadSnapshot['task']>, attention: ThreadSnapshot['attention'] = []) =>
    openingFace({ ...base, attention, task: { ...base.task, ...task } })
  const asks: ThreadSnapshot['attention'] = [
    {
      id: 'q1',
      kind: 'question',
      stuck: null,
      title: 'Which?',
      reason: '',
      command: null,
      question: { message: 'Which?', fields: [] },
      createdAt: '2026-10-10T12:00:00.000Z',
    },
  ]

  it('opens a change that is ready on its outputs', () => {
    expect(of({ kind: 'change', phase: 'ready', files: [file], commits: 1 })).toBe('out')
    expect(of({ phase: 'ready', files: [file] })).toBe('out')
  })

  it('opens a quick task with no branch on its conversation', () => {
    expect(of({ kind: 'plain', phase: 'ready', branch: null, files: [file] })).toBe('talk')
  })

  it('opens a prototype, a quick task that wrote files, on its conversation', () => {
    expect(of({ kind: 'plain', phase: 'ready', branch: 'althar/proto', commits: 2, files: [file] })).toBe('talk')
  })

  it('opens a review of someone else’s pull request on its conversation, where its draft is', () => {
    expect(of({ kind: 'review', phase: 'ready' })).toBe('talk')
  })

  it('opens a task with a question waiting on its conversation, whatever its kind', () => {
    expect(of({ kind: 'change', phase: 'ready', files: [file] }, asks)).toBe('talk')
    expect(of({ kind: 'plain', phase: 'waiting' }, asks)).toBe('talk')
  })

  it('opens a quick task that became a change on its outputs from then on', () => {
    expect(of({ kind: 'plain', phase: 'ready', files: [file], commits: 1 })).toBe('talk')
    expect(of({ kind: 'change', phase: 'ready', files: [file], commits: 1 })).toBe('out')
  })

  it('reads what it changed from git again as its screen shows again from where it was kept (`KeptScreens`)', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => snapshot()) })
    const services = servicesFor(client)
    const kept = (mode: 'visible' | 'hidden') => (
      <ServicesProvider value={services}>
        <Activity mode={mode}>
          <Task />
        </Activity>
      </ServicesProvider>
    )
    const view = render(kept('visible'))
    await waitFor(() => expect(client.getThread).toHaveBeenCalledWith({ threadId: 'th1', limit: 0, fresh: true }))
    // The person goes elsewhere, commits in its folder by hand, and comes back.
    view.rerender(kept('hidden'))
    vi.mocked(client.getThread).mockClear()
    view.rerender(kept('visible'))
    await waitFor(() => expect(client.getThread).toHaveBeenCalledWith({ threadId: 'th1', limit: 0, fresh: true }))
  })

  it('never shows what its lead was saying as its screen hid under a message sent a page later (`KeptScreens`)', async () => {
    const reply = { ...items.says('Found the race.', 'claude-code', 'old'), sequence: 2 }
    const getThread = vi.fn(async () => snapshot({ items: [{ ...items.you('Find the race'), sequence: 1 }, reply] }))
    const { client, emit } = fakeClient({ getThread })
    const services = servicesFor(client)
    const kept = (mode: 'visible' | 'hidden') => (
      <ServicesProvider value={services}>
        <Activity mode={mode}>
          <Task />
        </Activity>
      </ServicesProvider>
    )
    const view = render(kept('visible'))
    await screen.findByText('Found the race.')
    act(() => emit(streamed('old', 'Found the race. It was in the merge')))
    expect(await screen.findByText('Found the race. It was in the merge')).toBeTruthy()
    // The person goes elsewhere while it says the rest; a page more is said, then their new message.
    view.rerender(kept('hidden'))
    getThread.mockResolvedValue(snapshot({ items: [{ ...items.you('Now fix the other one'), sequence: 2 + PAGE }], earlier: true }))
    act(() => emit(changed('thread_item', 'new')))
    view.rerender(kept('visible'))
    await screen.findByText('Now fix the other one')
    expect(screen.queryByText(/It was in the merge/)).toBeNull()
  })

  it('shows the conversation, not the outputs, for a prototype that is ready', async () => {
    const ready = snapshot({ task: { ...base.task, kind: 'plain', phase: 'ready', files: [file] } })
    const { client } = fakeClient({ getThread: vi.fn(async () => ready) })
    withServices(<Task />, client)
    expect((await screen.findByRole('radio', { name: /Conversation/ })).getAttribute('aria-checked')).toBe('true')
  })

  it('keeps the view the person picked when they open the task again', async () => {
    const ready = snapshot({ task: { ...base.task, kind: 'plain', phase: 'ready', files: [file] } })
    const { client } = fakeClient({ getThread: vi.fn(async () => ready) })
    const first = withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
    expect(screen.getByRole('radio', { name: /Outputs/ }).getAttribute('aria-checked')).toBe('true')
    first.unmount()
    withServices(<Task />, client)
    expect((await screen.findByRole('radio', { name: /Outputs/ })).getAttribute('aria-checked')).toBe('true')
  })

  it('opens on the conversation when a call waits, though Outputs was picked before', async () => {
    const ready = snapshot({ task: { ...base.task, kind: 'plain', phase: 'ready', files: [file] } })
    const asking = snapshot({ task: { ...ready.task, phase: 'waiting' }, attention: asks })
    let current = ready
    const { client } = fakeClient({ getThread: vi.fn(async () => current) })
    const first = withServices(<Task />, client)
    await userEvent.click(await screen.findByRole('radio', { name: /Outputs/ }))
    first.unmount()
    current = asking
    withServices(<Task />, client)
    expect((await screen.findByRole('radio', { name: /Conversation/ })).getAttribute('aria-checked')).toBe('true')
  })

  it('keeps the page beside the conversation only: Outputs and Graph leave it out, and it comes back as it was', async () => {
    forgetPages()
    forgetChosenFaces()
    const page: PageState = {
      owner: 't1',
      address: 'http://localhost:5173/refunds',
      title: 'Refunds',
      loading: false,
      back: false,
      forward: false,
      viewport: 'fit',
      pointing: false,
      line: null,
      working: false,
    }
    pages.known(page)
    pages.place('t1', 'beside')
    const graph = [
      {
        id: 'r1',
        followUp: false,
        createdAt: '2025-01-01T09:00:00.000Z',
        endedAt: '2025-01-01T09:05:00.000Z',
        said: null,
        changedAt: null,
        steps: [
          {
            id: 's1',
            key: 'implement' as const,
            iteration: 0,
            state: 'done' as const,
            hold: null,
            agentId: 'claude-code',
            model: null,
            startedAt: '2025-01-01T09:00:00.000Z',
            endedAt: '2025-01-01T09:05:00.000Z',
            added: false,
          },
        ],
      },
    ]
    const { client } = fakeClient({ getThread: vi.fn(async () => thread({ task: { ...thread().task, graph } })) })
    const browser = fakePagesHost({ states: async () => [page] })
    withServices(<Task />, client, fakeHost({ pages: browser }))
    expect(await screen.findByRole('complementary', { name: 'Page' })).toBeTruthy()

    // Outputs leaves the page out, its space unreserved, and keeps the page for the conversation.
    await userEvent.click(screen.getByRole('radio', { name: /Outputs/ }))
    expect(screen.queryByRole('complementary', { name: 'Page' })).toBeNull()
    expect(pages.where('t1')).toBe('beside')
    expect(pages.state('t1')?.address).toBe(page.address)

    // So does Graph.
    await userEvent.click(screen.getByRole('radio', { name: /Graph/ }))
    expect(screen.queryByRole('complementary', { name: 'Page' })).toBeNull()
    expect(pages.where('t1')).toBe('beside')

    // Back on the conversation, the same page shows: it never closed or opened afresh.
    await userEvent.click(screen.getByRole('radio', { name: /Conversation/ }))
    const panel = await screen.findByRole('complementary', { name: 'Page' })
    expect((within(panel).getByRole('textbox', { name: 'Address' }) as HTMLInputElement).value).toBe('localhost:5173/refunds')
    expect(pages.state('t1')?.address).toBe(page.address)
    expect(browser.close).not.toHaveBeenCalled()
    expect(browser.open).not.toHaveBeenCalled()
  })

  describe('its run that stopped, as its prototype’s once Althar restarted (DEV-190)', () => {
    const stopped = () =>
      items.run({
        launchId: 'proc_lab',
        runnableId: 'run_lab',
        name: 'Lab',
        command: 'bunx vite scratch/lab',
        url: 'http://localhost:5173/',
        ended: { at: NOW, code: null, stopped: true, last: null },
      })
    const known = { id: 'proc_lab', shown: null, taskId: 't1', runnableId: 'run_lab' }

    it('comes back from its lead’s link to it in one press: beside the conversation, run again where it ran, its card in this thread', async () => {
      forgetPages()
      const said = items.says('The lab is up at [localhost:5173/lab](http://localhost:5173/lab?direction=b).', 'claude-code', 'reply')
      const { client } = fakeClient({ getThread: vi.fn(async () => thread({ items: [stopped(), said] })) })
      const browser = fakePagesHost()
      withServices(<Task />, client, fakeHost({ pages: browser }))
      await userEvent.click(await screen.findByRole('link', { name: /localhost:5173\/lab/ }))
      expect(browser.open).toHaveBeenCalledWith('t1', 'http://localhost:5173/lab?direction=b', known)
      await waitFor(() =>
        expect(client.runProject).toHaveBeenCalledWith({ projectId: 'p1', taskId: 't1', threadId: 'th1', runnableId: 'run_lab' }),
      )
      expect(pages.restartOf('t1')?.at).toBe('http://localhost:5173/lab?direction=b')
      forgetPages()
    })

    it('comes back at the page’s key, where nothing of it runs', async () => {
      forgetPages()
      const { client } = fakeClient({ getThread: vi.fn(async () => thread({ items: [stopped()] })) })
      const browser = fakePagesHost()
      withServices(<Task />, client, fakeHost({ pages: browser }))
      await screen.findByText('Lab')
      fireEvent.keyDown(window, { key: 'p' })
      expect(browser.open).toHaveBeenCalledWith('t1', 'http://localhost:5173/', known)
      await waitFor(() =>
        expect(client.runProject).toHaveBeenCalledWith({ projectId: 'p1', taskId: 't1', threadId: 'th1', runnableId: 'run_lab' }),
      )
      forgetPages()
    })

    it('asks its lead to start a page of its own that no run of it answered at, in the person’s words, as the composer sends', async () => {
      forgetPages()
      const page: PageState = {
        owner: 't1',
        address: 'http://localhost:3000/',
        title: '',
        loading: false,
        back: false,
        forward: false,
        viewport: 'fit',
        pointing: false,
        line: { kind: 'failed', host: 'localhost:3000' },
        working: false,
      }
      pages.known(page)
      pages.place('t1', 'beside')
      const { client } = fakeClient({ getThread: vi.fn(async () => thread()) })
      withServices(<Task />, client, fakeHost({ pages: fakePagesHost({ states: async () => [page] }) }))
      const line = (await screen.findByText('localhost:3000 didn’t answer.')).closest('output') as HTMLElement
      await userEvent.click(within(line).getByRole('button', { name: 'Ask the lead to start it' }))
      await waitFor(() =>
        expect(client.send).toHaveBeenCalledWith(
          expect.objectContaining({
            threadId: 'th1',
            body: 'The page at localhost:3000 has stopped. Start it again and send me its link.',
          }),
        ),
      )
      forgetPages()
    })
  })
})

function scrollEarlier() {
  const thread = document.querySelector<HTMLElement>('section[data-arrivals]')!
  let box = thread.parentElement!
  while (!/(auto|scroll)/.test(getComputedStyle(box).overflowY) && box.parentElement) box = box.parentElement
  Object.defineProperty(box, 'clientHeight', { configurable: true, value: 600 })
  fireEvent.scroll(box)
}

afterEach(() => {
  if (vi.isMockFunction(window.getComputedStyle)) vi.mocked(window.getComputedStyle).mockRestore()
})
