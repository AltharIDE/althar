import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from '@tanstack/react-router'
import { act, fireEvent, render, renderHook, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { type Launch, THREAD_LINK_FEATURE, workerPreviewAddress } from '@althar/contracts'

import type { PageKey, PageLine, PageState, Pointed } from '../../../../src/main/browser/page'
import type { DictationHost, Host, PagesHost } from '../../../../src/renderer/data/Services'
import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { coveredNow } from '../../../../src/renderer/features/browser/cover'
import {
  type ConversationRuns,
  type PageOpener,
  PageOpenerProvider,
  runAtOf,
  spotOn,
  useOpener,
} from '../../../../src/renderer/features/browser/opener'
import type { RunContent } from '../../../../src/renderer/shared/thread/thread'
import { forgetPages, pages, storedFrom, usePage } from '../../../../src/renderer/features/browser/pages'
import { pageRoute } from '../../../../src/renderer/features/browser/route'
import { rootRoute } from '../../../../src/renderer/root'
import { PageView } from '../../../../src/renderer/features/browser/PageView'
import { commentsOf, forgetComments, gather } from '../../../../src/renderer/shared/composer/comments'
import { CarriedAtFoot } from '../../../../src/renderer/shared/dictation/Carried'
import { LooseDictation } from '../../../../src/renderer/shared/dictation/Loose'
import { fakeClient, fakeHost } from '../../../fixtures'
import { servicesFor } from '../../../render'

/*
 * A page beside a conversation, as the window shows it (ADR-100): the bar
 * drives the page in the main process, the page is laid where the panel
 * keeps its place and steps aside for what opens over it, a comment pointed
 * at it is written over a picture of it and waits in the conversation's
 * draft, and a run's or a link's address opens beside the conversation or
 * in the person's browser, as the person keeps links.
 */

// The window's dictation hears a microphone that heard two seconds of something.
vi.mock('../../../../src/renderer/shared/dictation/recorder', () => ({
  record: vi.fn(async () => {
    const heard = () => ({ samples: new Float32Array(32_000), sampleRate: 16_000 })
    return { peek: heard, stop: heard, cancel: vi.fn(), use: vi.fn(async () => {}) }
  }),
}))

const OWNER = `task_${'a1'.repeat(16)}`
const PROJECT = `proj_${'b2'.repeat(16)}`
const DRAFT = 'task:thr_1'
const PLACE = { x: 640, y: 120, width: 640, height: 700 }

const stateOf = (overrides: Partial<PageState> = {}): PageState => ({
  owner: OWNER,
  address: 'http://localhost:5173/refunds',
  title: 'Refunds',
  loading: false,
  back: true,
  forward: false,
  viewport: 'fit',
  pointing: false,
  line: null,
  working: false,
  ...overrides,
})

const pointed: Pointed = {
  picked: {
    selector: 'main > div.banner',
    label: 'div.banner',
    text: 'Something went wrong.',
    rect: { x: 24, y: 124, width: 592, height: 56 },
    font: '15px · 400 · Inter',
    colour: '#26262b',
    background: '#f6e3e1',
    page: { width: 640, height: 700 },
  },
  crop: null,
  cropSize: null,
  still: 'data:image/jpeg;base64,AAAA',
  scale: 1,
  at: { x: 24, y: 124, width: 592, height: 56 },
  address: 'http://localhost:5173/refunds',
  viewport: 'fit',
}

/** The main process's pages, as a test holds them: each call kept, and what it says of a page sent when the test says. */
const fakePages = () => {
  const states = new Set<(state: PageState) => void>()
  const keys = new Set<(owner: string, key: PageKey) => void>()
  const closings = new Set<(owner: string) => void>()
  const openings = new Set<(owner: string) => void>()
  const host: PagesHost = {
    open: vi.fn(async (owner: string, address: string) => stateOf({ owner, address })),
    states: vi.fn(async () => []),
    show: vi.fn(),
    move: vi.fn(async () => {}),
    viewport: vi.fn(async () => {}),
    point: vi.fn(async () => pointed),
    stopPointing: vi.fn(async () => {}),
    pins: vi.fn(async () => null),
    find: vi.fn(async () => pointed),
    still: vi.fn(async () => 'data:image/jpeg;base64,BBBB'),
    cover: vi.fn(async () => {}),
    outside: vi.fn(async () => {}),
    dismiss: vi.fn(async () => {}),
    close: vi.fn(async () => {}),
    clear: vi.fn(async () => {}),
    clearAll: vi.fn(async () => {}),
    onState: (listener) => {
      states.add(listener)
      return () => void states.delete(listener)
    },
    onKey: (listener) => {
      keys.add(listener)
      return () => void keys.delete(listener)
    },
    onOpened: (listener) => {
      openings.add(listener)
      return () => void openings.delete(listener)
    },
    onClosed: (listener) => {
      closings.add(listener)
      return () => void closings.delete(listener)
    },
  }
  return {
    host,
    // As main says it: heard by the window's store whether or not the view listens yet.
    say: (state: PageState) =>
      act(() => {
        pages.known(state)
        states.forEach((listener) => listener(state))
      }),
    press: (key: PageKey) => act(() => keys.forEach((listener) => listener(OWNER, key))),
    // A page main closed of itself, as its task was done.
    closed: (owner = OWNER) => act(() => closings.forEach((listener) => listener(owner))),
    // A page a lead opened that no window shows yet.
    opened: (owner = OWNER) => act(() => openings.forEach((listener) => listener(owner))),
  }
}

/* The page's place has the panel's size: jsdom lays nothing out, so its box is the test's. */
let measured = PLACE
beforeEach(() => {
  measured = PLACE
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const { x, y, width, height } = this.className.includes('place') ? measured : { x: 0, y: 0, width: 0, height: 0 }
    return { x, y, width, height, left: x, top: y, right: x + width, bottom: y + height, toJSON: () => ({}) } as DOMRect
  })
})
afterEach(() => {
  vi.restoreAllMocks()
  forgetComments()
})

/** The page beside a task's conversation, in a window with a router, as its screen shows it. */
const shown = (pagesHost: PagesHost, onDock = vi.fn(), host: Host = fakeHost({ pages: pagesHost })) => {
  const root = createRootRoute({ component: () => <Outlet /> })
  const page = createRoute({
    getParentRoute: () => root,
    path: '/',
    component: () => <PageView owner={OWNER} kind="task" draft={DRAFT} where="beside" onDock={onDock} />,
  })
  const settings = createRoute({ getParentRoute: () => root, path: '/settings/$section', component: () => <p>Settings</p> })
  const router = createRouter({ routeTree: root.addChildren([page, settings]), history: createMemoryHistory({ initialEntries: ['/'] }) })
  const view = render(
    <ServicesProvider value={servicesFor(fakeClient().client, host)}>
      <RouterProvider router={router} />
    </ServicesProvider>,
  )
  return { ...view, router, onDock }
}

const panel = () => screen.getByRole('complementary', { name: 'Page' })

describe('the page’s bar', () => {
  it('shows the page as main says it, and drives it: back, forward, reload, an address typed, its size, out, a tab', async () => {
    const fake = fakePages()
    const { onDock } = shown(fake.host)
    fake.say(stateOf())
    const bar = within(await screen.findByRole('complementary', { name: 'Page' }))
    expect((bar.getByRole('textbox', { name: 'Address' }) as HTMLInputElement | HTMLTextAreaElement).value).toBe('localhost:5173/refunds')
    expect((bar.getByRole('button', { name: 'Forward' }) as HTMLButtonElement).disabled).toBe(true)
    await userEvent.click(bar.getByRole('button', { name: 'Back' }))
    await userEvent.click(bar.getByRole('button', { name: 'Reload' }))
    expect(fake.host.move).toHaveBeenCalledWith(OWNER, 'back')
    expect(fake.host.move).toHaveBeenCalledWith(OWNER, 'reload')
    await userEvent.click(bar.getByRole('textbox', { name: 'Address' }))
    await userEvent.keyboard('althar.ai/changelog{Enter}')
    expect(fake.host.open).toHaveBeenCalledWith(OWNER, 'althar.ai/changelog')
    await userEvent.click(bar.getByRole('button', { name: 'Viewport' }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: /Phone/ }))
    expect(fake.host.viewport).toHaveBeenCalledWith(OWNER, 'phone')
    await userEvent.click(bar.getByRole('button', { name: 'Open in your browser' }))
    expect(fake.host.outside).toHaveBeenCalledWith(OWNER, 'page')
    await userEvent.click(bar.getByRole('button', { name: 'Open as a tab' }))
    expect(onDock).toHaveBeenCalled()
  })

  it('says loading with Stop, and the size it lays the page out at', async () => {
    const fake = fakePages()
    shown(fake.host)
    fake.say(stateOf({ loading: true, viewport: 'phone' }))
    const bar = within(await screen.findByRole('complementary', { name: 'Page' }))
    await userEvent.click(bar.getByRole('button', { name: 'Stop loading' }))
    expect(fake.host.move).toHaveBeenCalledWith(OWNER, 'stop')
    expect(bar.getByRole('button', { name: 'Viewport: Phone' }).textContent).toContain('390 × 844')
  })

  it('offers nothing to point at or open elsewhere before anything loaded, and says what will be there', async () => {
    const fake = fakePages()
    shown(fake.host)
    fake.say(stateOf({ address: '' }))
    await screen.findByRole('complementary', { name: 'Page' })
    expect(screen.queryByRole('button', { name: 'Comment' })).toBeNull()
    expect(screen.getByText('Type an address, or open a link from the conversation.')).toBeTruthy()
  })

  it('says how long its cookies are kept, goes where that is changed, and clears them at the person’s word', async () => {
    const fake = fakePages()
    const { router } = shown(fake.host)
    fake.say(stateOf())
    await userEvent.click(
      within(await screen.findByRole('complementary', { name: 'Page' })).getByRole('button', { name: 'Its own session' }),
    )
    expect(await screen.findByText('This task’s own session')).toBeTruthy()
    expect(screen.getByText('Cookies kept until the task is done.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Clear its cookies and storage' }))
    expect(fake.host.clear).toHaveBeenCalledWith(OWNER)
    await userEvent.click(screen.getByRole('button', { name: 'Change' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/settings/browser'))
  })

  it('closes the page, which forgets it', async () => {
    const fake = fakePages()
    shown(fake.host)
    pages.place(OWNER, 'beside')
    fake.say(stateOf())
    await userEvent.click(within(await screen.findByRole('complementary', { name: 'Page' })).getByRole('button', { name: 'Close' }))
    expect(fake.host.close).toHaveBeenCalledWith(OWNER)
    expect(pages.where(OWNER)).toBeNull()
  })
})

describe('the line under the bar', () => {
  const lines: ReadonlyArray<readonly [PageLine, string, string | null]> = [
    [{ kind: 'refused', refusal: 'file' }, 'Files on this computer don’t open here.', null],
    [{ kind: 'refused', refusal: 'scheme' }, 'Only web pages open here.', null],
    [{ kind: 'refused', refusal: 'address' }, 'That isn’t a web address.', null],
    [{ kind: 'sign-in', service: 'Linear' }, 'Linear’s sign-in opened in your browser.', null],
    [
      { kind: 'asked', asked: 'camera', host: 'localhost:5173' },
      'localhost:5173 asked for the camera, which pages here don’t get.',
      'Open in your browser',
    ],
    [{ kind: 'download', name: 'report.csv', offered: true }, 'report.csv wasn’t downloaded here.', 'Download in your browser'],
    [{ kind: 'download', name: 'blob.bin', offered: false }, 'blob.bin wasn’t downloaded here.', null],
    [{ kind: 'failed', host: 'localhost:5173' }, 'localhost:5173 didn’t answer.', 'Reload'],
    [{ kind: 'preview' }, 'The preview couldn’t load a file it needs. Check the run’s output.', 'Reload'],
    [{ kind: 'gone' }, 'The page stopped.', 'Reload'],
  ]

  it.each(lines)('says %j plainly, with what can be done about it', async (line, words, action) => {
    const fake = fakePages()
    shown(fake.host)
    fake.say(stateOf({ line }))
    const status = await screen.findByRole('status')
    expect(status.textContent).toContain(words)
    if (action !== null) await userEvent.click(within(status).getByRole('button', { name: action }))
    if (action === 'Open in your browser') expect(fake.host.outside).toHaveBeenCalledWith(OWNER, 'page')
    if (action === 'Download in your browser') expect(fake.host.outside).toHaveBeenCalledWith(OWNER, 'download')
    if (action === 'Reload') expect(fake.host.move).toHaveBeenCalledWith(OWNER, 'reload')
    const dismiss = within(status).queryByRole('button', { name: 'Dismiss' })
    if (dismiss !== null) {
      await userEvent.click(dismiss)
      expect(fake.host.dismiss).toHaveBeenCalledWith(OWNER)
    }
  })
})

describe('a run on a worker the page shows', () => {
  const PROJECT_ID = `proj_${'b2'.repeat(16)}`
  const RUN = `proc_${'c3'.repeat(16)}`
  const kept = { id: RUN, projectId: PROJECT_ID, shown: 'hermes-box:5173', taskId: OWNER, runnableId: 'run_1' }
  const launchOf = (id: string, over: Partial<Launch> = {}): Launch => ({
    id,
    taskId: OWNER,
    runnableId: 'run_1',
    where: 'This task',
    command: 'bun dev',
    url: workerPreviewAddress(PROJECT_ID, id),
    shown: 'hermes-box:5173',
    workerId: `wrk_${'3'.repeat(32)}`,
    startedAt: '2026-12-02T21:00:00Z',
    ended: null,
    ...over,
  })
  /** The page beside a task's conversation, or in a tab with no conversation's opener, on a project whose runs the test says. */
  const besideRuns = (pagesHost: PagesHost, launches: ReadonlyArray<Launch>, opener?: Partial<PageOpener>) => {
    const fake = fakeClient({ listLaunches: vi.fn(async () => launches) })
    const view = <PageView owner={OWNER} kind="task" draft={DRAFT} where={opener === undefined ? 'tab' : 'beside'} onDock={vi.fn()} />
    render(
      <ServicesProvider value={servicesFor(fake.client, fakeHost({ pages: pagesHost }))}>
        {opener === undefined ? (
          view
        ) : (
          <PageOpenerProvider value={{ run: vi.fn(), link: vi.fn(), links: 'local', ...opener }}>{view}</PageOpenerProvider>
        )}
      </ServicesProvider>,
    )
    return fake
  }

  it('says where the run answers on its worker in the bar, not the tunnel’s own address', async () => {
    const fake = fakePages()
    besideRuns(fake.host, [launchOf(RUN)], {})
    fake.say(stateOf({ address: 'http://127.0.0.1:52011/refunds?open=1', run: kept }))
    expect(await screen.findByDisplayValue('hermes-box:5173/refunds?open=1')).toBeTruthy()
    await act(async () => {})
    expect(screen.queryByRole('status')).toBeNull()
  })

  it('shows progress through a long worker load and clears it when the page settles', async () => {
    const fake = fakePages()
    besideRuns(fake.host, [launchOf(RUN)], {})
    const page = { address: 'http://127.0.0.1:52011/', run: kept, previewFiles: 120 }
    fake.say(stateOf({ ...page, loading: true }))
    expect((await screen.findByRole('status')).textContent).toContain('120 files received')
    fake.say(stateOf({ ...page, loading: false }))
    await waitFor(() => expect(screen.queryByRole('status')).toBeNull())
  })

  it('says the run stopped once it is gone from the project’s runs, and runs it again with its card in the conversation', async () => {
    const fake = fakePages()
    const again = vi.fn(async () => true)
    besideRuns(fake.host, [], { again })
    fake.say(stateOf({ address: 'http://127.0.0.1:52011/', run: kept, line: { kind: 'failed', host: '127.0.0.1:52011' } }))
    // Once the project's runs are read, it says the run stopped rather than that the page didn't answer.
    await screen.findByText('This run has stopped, so hermes-box:5173 doesn’t answer.')
    const status = screen.getByRole('status')
    await userEvent.click(within(status).getByRole('button', { name: 'Run again' }))
    expect(again).toHaveBeenCalledWith(kept)
  })

  it('reads its run afresh on coming back to it, where it stopped while the page was elsewhere', async () => {
    const fake = fakePages()
    const listLaunches = vi.fn(async () => [launchOf(RUN)])
    const client = fakeClient({ listLaunches })
    render(
      <ServicesProvider value={servicesFor(client.client, fakeHost({ pages: fake.host }))}>
        <PageView owner={OWNER} kind="task" draft={DRAFT} where="tab" onDock={vi.fn()} />
      </ServicesProvider>,
    )
    fake.say(stateOf({ address: 'http://127.0.0.1:52011/', run: kept }))
    await waitFor(() => expect(listLaunches).toHaveBeenCalledTimes(1))
    await act(async () => {})
    expect(screen.queryByText(/This run has stopped/)).toBeNull()
    // Elsewhere, where what the project's runs did goes unheard: the run stops meanwhile.
    fake.say(stateOf({ address: 'https://example.com/' }))
    listLaunches.mockResolvedValue([])
    act(() => client.emit({ _tag: 'Launches', projectId: PROJECT_ID, launches: [] }))
    // Back on it, it says so at once from a fresh read.
    fake.say(stateOf({ address: 'http://127.0.0.1:52011/', run: kept }))
    expect(await screen.findByText('This run has stopped, so hermes-box:5173 doesn’t answer.')).toBeTruthy()
    expect(listLaunches).toHaveBeenCalledTimes(2)
  })

  it('in a tab of its own, with no conversation, runs it again itself, and goes on to the new run once it answers', async () => {
    const fake = fakePages()
    const client = besideRuns(fake.host, [launchOf(RUN, { ended: { at: '2026-12-02T21:05:00Z', code: 0 } })])
    fake.say(stateOf({ address: 'http://127.0.0.1:52011/', run: kept }))
    const status = await screen.findByRole('status')
    await userEvent.click(within(status).getByRole('button', { name: 'Run again' }))
    expect(client.client.runProject).toHaveBeenCalledWith({ projectId: PROJECT_ID, taskId: OWNER, threadId: null, runnableId: 'run_1' })
    const next = `proc_${'e5'.repeat(16)}`
    act(() => client.emit({ _tag: 'Launches', projectId: PROJECT_ID, launches: [launchOf(next, { url: null })] }))
    expect(fake.host.open).not.toHaveBeenCalled()
    act(() => client.emit({ _tag: 'Launches', projectId: PROJECT_ID, launches: [launchOf(next)] }))
    await waitFor(() =>
      expect(fake.host.open).toHaveBeenCalledWith(OWNER, workerPreviewAddress(PROJECT_ID, next), {
        id: next,
        shown: 'hermes-box:5173',
        taskId: OWNER,
        runnableId: 'run_1',
      }),
    )
  })
})

describe('a run on this computer the page shows, once it stopped (DEV-190)', () => {
  const PROJECT_ID = `proj_${'b2'.repeat(16)}`
  const RUN = `proc_${'c3'.repeat(16)}`
  const NEXT = `proc_${'e5'.repeat(16)}`
  const launchOf = (id: string, over: Partial<Launch> = {}): Launch => ({
    id,
    taskId: OWNER,
    runnableId: 'run_lab',
    where: 'Refunds prototype',
    command: 'bunx vite scratch/lab',
    url: 'http://localhost:5173/',
    startedAt: '2026-12-02T21:00:00Z',
    ended: null,
    ...over,
  })
  /** The run's card in the task's thread, as Althar's restart left it: stopped. */
  const card: RunContent = {
    launchId: RUN,
    taskId: OWNER,
    runnableId: 'run_lab',
    name: 'Lab',
    where: 'Refunds prototype',
    command: 'bunx vite scratch/lab',
    url: 'http://localhost:5173/',
    startedAt: '2026-12-02T21:00:00Z',
    ended: { at: '2026-12-02T23:00:00Z', code: null, stopped: true, last: null },
  }
  const known = { id: RUN, projectId: PROJECT_ID, shown: null, taskId: OWNER, runnableId: 'run_lab' }
  const runsOf = (over: Partial<ConversationRuns> = {}): ConversationRuns => ({
    launches: [],
    again: vi.fn(async () => true),
    projectId: PROJECT_ID,
    cards: [card],
    ...over,
  })
  /** The page beside the task's conversation, whose opener knows its runs as the task does. */
  const beside = (pagesHost: PagesHost, launches: ReadonlyArray<Launch>, runs: ConversationRuns = runsOf()) => {
    const fake = fakeClient({ listLaunches: vi.fn(async () => launches) })
    const host = fakeHost({ pages: pagesHost })
    const Shown = () => {
      const opener = useOpener(OWNER, undefined, runs)
      return (
        <PageOpenerProvider value={opener}>
          <PageView owner={OWNER} kind="task" draft={DRAFT} where="beside" onDock={vi.fn()} />
        </PageOpenerProvider>
      )
    }
    render(
      <ServicesProvider value={servicesFor(fake.client, host)}>
        <Shown />
      </ServicesProvider>,
    )
    return fake
  }
  afterEach(() => forgetPages())

  it('is known by the port its card says it answered at, a live run there first, never a branch’s', () => {
    const runs = runsOf()
    expect(runAtOf('http://localhost:5173/lab?direction=b#c', runs)).toEqual(known)
    expect(runAtOf('http://127.0.0.1:5173/', runs)).toEqual(known)
    expect(runAtOf('http://localhost:6006/', runs)).toBeUndefined()
    expect(runAtOf('https://example.com:5173/', runs)).toBeUndefined()
    expect(runAtOf('http://localhost:5173/', { ...runs, projectId: undefined })).toBeUndefined()
    expect(
      runAtOf('http://localhost:5173/', { ...runs, cards: [{ ...card, ref: { kind: 'branch', which: 'feature/x' } }] }),
    ).toBeUndefined()
    // Run again since, it is the one running there now.
    const running = runsOf({ launches: [launchOf(NEXT, { runnableId: 'run_other' })] })
    expect(runAtOf('http://localhost:5173/', running)).toEqual({ ...known, id: NEXT, runnableId: 'run_other' })
  })

  it('goes back where the page was, on the new run’s address, but a worker’s, which says its own', () => {
    expect(spotOn('http://localhost:5173/lab?direction=b#c', 'http://localhost:5174/')).toBe('http://localhost:5174/lab?direction=b#c')
    expect(spotOn('chrome-error://chromewebdata/', 'http://localhost:5173/')).toBe('http://localhost:5173/')
    const tunnel = workerPreviewAddress(PROJECT_ID, NEXT)
    expect(spotOn('http://127.0.0.1:52011/refunds', tunnel)).toBe(tunnel)
  })

  it('says it stopped, by where it answered, and shows it starting from the press of Run again, then goes on to it where it was', async () => {
    const fake = fakePages()
    const runs = runsOf()
    const client = beside(fake.host, [], runs)
    fake.say(stateOf({ address: 'http://localhost:5173/lab?direction=b', line: { kind: 'failed', host: 'localhost:5173' } }))
    // Once the project's runs are read, it says the run stopped rather than that the page didn't answer.
    await screen.findByText('This run has stopped, so localhost:5173 doesn’t answer.')
    await userEvent.click(within(screen.getByRole('status')).getByRole('button', { name: 'Run again' }))
    // At once, before the run says where it answers.
    expect(screen.getByRole('status').textContent).toContain('Starting the run again…')
    expect(runs.again).toHaveBeenCalledWith(known)
    act(() => client.emit({ _tag: 'Launches', projectId: PROJECT_ID, launches: [launchOf(NEXT, { url: null })] }))
    expect(fake.host.open).not.toHaveBeenCalled()
    act(() => client.emit({ _tag: 'Launches', projectId: PROJECT_ID, launches: [launchOf(NEXT, { url: 'http://localhost:5174/' })] }))
    await waitFor(() =>
      expect(fake.host.open).toHaveBeenCalledWith(OWNER, 'http://localhost:5174/lab?direction=b', {
        id: NEXT,
        shown: null,
        taskId: OWNER,
        runnableId: 'run_lab',
      }),
    )
    expect(pages.restartOf(OWNER)).toBeNull()
  })

  it('says it didn’t start where it ended first, and asks the lead to, in the person’s words', async () => {
    const fake = fakePages()
    const ask = vi.fn()
    const runs = runsOf({ ask })
    const before = launchOf(`proc_${'a0'.repeat(16)}`, { ended: { at: '2026-12-02T22:00:00Z', code: 1 } })
    const client = beside(fake.host, [before], runs)
    fake.say(stateOf({ address: 'http://localhost:5173/lab', line: { kind: 'failed', host: 'localhost:5173' } }))
    await screen.findByText('This run has stopped, so localhost:5173 doesn’t answer.')
    await userEvent.click(within(screen.getByRole('status')).getByRole('button', { name: 'Run again' }))
    // What had ended before it was asked for again is not what didn't start.
    act(() => client.emit({ _tag: 'Launches', projectId: PROJECT_ID, launches: [before] }))
    expect(screen.getByRole('status').textContent).toContain('Starting the run again…')
    act(() =>
      client.emit({
        _tag: 'Launches',
        projectId: PROJECT_ID,
        launches: [launchOf(NEXT, { url: null, ended: { at: '2026-12-02T23:01:00Z', code: 1 } })],
      }),
    )
    const failed = await screen.findByText('The run didn’t start again.')
    await userEvent.click(within(failed.closest('output') as HTMLElement).getByRole('button', { name: 'Ask the lead to start it' }))
    expect(ask).toHaveBeenCalledWith('The page at localhost:5173 has stopped. Start it again and send me its link.')
    expect(pages.restartOf(OWNER)).toBeNull()
  })

  it('says it didn’t start where it was refused, and runs it again from there where there is no lead to ask', async () => {
    const fake = fakePages()
    const again = vi.fn(async () => false)
    beside(fake.host, [], runsOf({ again }))
    fake.say(stateOf({ address: 'http://localhost:5173/lab', line: { kind: 'failed', host: 'localhost:5173' } }))
    await screen.findByText('This run has stopped, so localhost:5173 doesn’t answer.')
    await userEvent.click(within(screen.getByRole('status')).getByRole('button', { name: 'Run again' }))
    await screen.findByText('The run didn’t start again.')
    await userEvent.click(within(screen.getByRole('status')).getByRole('button', { name: 'Run again' }))
    expect(again).toHaveBeenCalledTimes(2)
    // Let be, it goes, and the run says it stopped again.
    await screen.findByText('The run didn’t start again.')
    await userEvent.click(within(screen.getByRole('status')).getByRole('button', { name: 'Dismiss' }))
    expect(await screen.findByText('This run has stopped, so localhost:5173 doesn’t answer.')).toBeTruthy()
  })

  it('says nothing of a run that is up', async () => {
    const fake = fakePages()
    beside(fake.host, [launchOf(RUN)])
    fake.say(stateOf({ address: 'http://localhost:5173/lab' }))
    await act(async () => {})
    expect(screen.queryByRole('status')).toBeNull()
  })

  it('says nothing of one that stopped where its page answers, as something else at its port since', async () => {
    const fake = fakePages()
    const client = beside(fake.host, [])
    fake.say(stateOf({ address: 'http://localhost:5173/lab' }))
    await waitFor(() => expect(client.client.listLaunches).toHaveBeenCalled())
    await act(async () => {})
    expect(screen.queryByRole('status')).toBeNull()
  })

  it('offers only Reload where the run at its port is up but the page didn’t answer yet', async () => {
    const fake = fakePages()
    beside(fake.host, [launchOf(RUN)], runsOf({ ask: vi.fn() }))
    fake.say(stateOf({ address: 'http://localhost:5173/lab', line: { kind: 'failed', host: 'localhost:5173' } }))
    const status = await screen.findByRole('status')
    expect(status.textContent).toContain('localhost:5173 didn’t answer.')
    expect(within(status).getByRole('button', { name: 'Reload' })).toBeTruthy()
    expect(within(status).queryByRole('button', { name: 'Ask the lead to start it' })).toBeNull()
  })

  it('offers to ask the lead to start a page on this computer that no run of the task answered at, beside Reload', async () => {
    const fake = fakePages()
    const ask = vi.fn()
    beside(fake.host, [], runsOf({ ask, cards: [] }))
    fake.say(stateOf({ address: 'http://localhost:3000/', line: { kind: 'failed', host: 'localhost:3000' } }))
    const status = await screen.findByRole('status')
    expect(status.textContent).toContain('localhost:3000 didn’t answer.')
    await userEvent.click(within(status).getByRole('button', { name: 'Reload' }))
    expect(fake.host.move).toHaveBeenCalledWith(OWNER, 'reload')
    await userEvent.click(within(status).getByRole('button', { name: 'Ask the lead to start it' }))
    expect(ask).toHaveBeenCalledWith('The page at localhost:3000 has stopped. Start it again and send me its link.')
  })

  it('offers no lead for a page on the web that didn’t answer', async () => {
    const fake = fakePages()
    beside(fake.host, [], runsOf({ ask: vi.fn() }))
    fake.say(stateOf({ address: 'https://example.com/', line: { kind: 'failed', host: 'example.com' } }))
    const status = await screen.findByRole('status')
    expect(within(status).queryByRole('button', { name: 'Ask the lead to start it' })).toBeNull()
  })

  it('comes back from a link to it in one press: beside the conversation, started again where it ran', async () => {
    const fake = fakePages()
    const onShow = vi.fn()
    const runs = runsOf()
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ServicesProvider value={servicesFor(fakeClient().client, fakeHost({ pages: fake.host }))}>{children}</ServicesProvider>
    )
    const { result } = renderHook(() => useOpener(OWNER, onShow, runs), { wrapper })
    act(() => result.current.link('http://localhost:5173/lab?direction=c'))
    expect(pages.where(OWNER)).toBe('beside')
    expect(onShow).toHaveBeenCalled()
    expect(fake.host.open).toHaveBeenCalledWith(OWNER, 'http://localhost:5173/lab?direction=c', {
      id: RUN,
      shown: null,
      taskId: OWNER,
      runnableId: 'run_lab',
    })
    expect(runs.again).toHaveBeenCalledWith(known)
    expect(pages.restartOf(OWNER)).toEqual({ run: known, at: 'http://localhost:5173/lab?direction=c', before: [], failed: false })
    // A link to a run that is up opens as any link does; one to no run of it too.
    const up = runsOf({ launches: [launchOf(RUN)] })
    const { result: live } = renderHook(() => useOpener(OWNER, onShow, up), { wrapper })
    act(() => live.current.link('http://localhost:5173/lab'))
    expect(up.again).not.toHaveBeenCalled()
    act(() => live.current.link('http://localhost:3000/'))
    expect(fake.host.open).toHaveBeenLastCalledWith(OWNER, 'http://localhost:3000/')
  })

  it('runs one that isn’t the conversation’s itself, with no card, where its link stopped', async () => {
    const fake = fakePages()
    const client = fakeClient()
    const runs = runsOf({ again: vi.fn(() => null) })
    const wrapper = ({ children }: { children: ReactNode }) => (
      <ServicesProvider value={servicesFor(client.client, fakeHost({ pages: fake.host }))}>{children}</ServicesProvider>
    )
    const { result } = renderHook(() => useOpener(OWNER, undefined, runs), { wrapper })
    act(() => result.current.link('http://localhost:5173/'))
    expect(client.client.runProject).toHaveBeenCalledWith({ projectId: PROJECT_ID, taskId: OWNER, threadId: null, runnableId: 'run_lab' })
  })
})

describe('the lead at work on the page', () => {
  const task = 'The lead is at work on this page. A click or key press from you stops the lead.'
  const project = 'The coordinator is at work on this page. A click or key press from you stops the coordinator.'

  it('says who is at work under the bar, and that the person’s own press stops them, and goes when they have stopped', async () => {
    const fake = fakePages()
    shown(fake.host)
    fake.say(stateOf({ working: true }))
    expect((await screen.findByRole('status')).textContent).toBe(task)
    expect(within(screen.getByRole('status')).queryByRole('button')).toBeNull()
    fake.say(stateOf({ working: false }))
    await waitFor(() => expect(screen.queryByRole('status')).toBeNull())
  })

  it('names the coordinator on a project’s page', async () => {
    const root = createRootRoute({ component: () => <Outlet /> })
    const page = createRoute({
      getParentRoute: () => root,
      path: '/',
      component: () => <PageView owner={PROJECT} kind="project" draft="coordinator:proj_1" where="beside" onDock={vi.fn()} />,
    })
    const router = createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ['/'] }) })
    const fake = fakePages()
    render(
      <ServicesProvider value={servicesFor(fakeClient().client, fakeHost({ pages: fake.host }))}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    fake.say(stateOf({ owner: PROJECT, working: true }))
    expect((await screen.findByRole('status')).textContent).toBe(project)
  })

  it('leaves the line to what the page refused or sent out while the lead is at work', async () => {
    const fake = fakePages()
    shown(fake.host)
    fake.say(stateOf({ working: true, line: { kind: 'refused', refusal: 'file' } }))
    const status = await screen.findByRole('status')
    expect(status.textContent).toContain('Files on this computer don’t open here.')
    expect(status.textContent).not.toContain('at work')
  })
})

describe('where the page is laid', () => {
  it('is the panel’s place, measured, and nowhere once the panel goes', async () => {
    const fake = fakePages()
    const { unmount } = shown(fake.host)
    fake.say(stateOf())
    await waitFor(() => expect(fake.host.show).toHaveBeenCalledWith(OWNER, PLACE, 'beside'))
    unmount()
    expect(fake.host.show).toHaveBeenLastCalledWith(OWNER, null)
  })

  it('steps aside for a picture of it while something of the window’s is over it, and comes back after', async () => {
    const fake = fakePages()
    shown(fake.host)
    fake.say(stateOf())
    await screen.findByRole('complementary', { name: 'Page' })
    const menu = document.createElement('div')
    menu.dataset.state = 'open'
    vi.spyOn(menu, 'getBoundingClientRect').mockReturnValue({
      x: 900,
      y: 140,
      width: 200,
      height: 200,
      left: 900,
      top: 140,
      right: 1100,
      bottom: 340,
    } as DOMRect)
    act(() => document.body.append(menu))
    await waitFor(() => expect(fake.host.still).toHaveBeenCalledWith(OWNER))
    const picture = await waitFor(() => {
      const found = document.querySelector<HTMLImageElement>('img[src="data:image/jpeg;base64,BBBB"]')
      if (found === null) throw new Error('No picture yet.')
      return found
    })
    fireEvent.load(picture)
    expect(fake.host.cover).toHaveBeenCalledWith(OWNER, true)
    act(() => menu.remove())
    await waitFor(() => expect(fake.host.cover).toHaveBeenLastCalledWith(OWNER, false))
  })
})

describe('a comment on the page', () => {
  it('is pointed at, written over a picture of the page, and waits in the conversation’s draft with its pin', async () => {
    const fake = fakePages()
    shown(fake.host)
    fake.say(stateOf())
    await userEvent.click(within(await screen.findByRole('complementary', { name: 'Page' })).getByRole('button', { name: 'Comment' }))
    expect(fake.host.point).toHaveBeenCalledWith(OWNER)
    const box = await screen.findByRole('textbox', { name: 'Comment on div.banner' })
    expect(document.querySelector('img[src="data:image/jpeg;base64,AAAA"]')).not.toBeNull()
    await userEvent.type(box, 'Say what happened.{Enter}')
    await waitFor(() => expect(commentsOf(DRAFT).map((one) => one.note)).toEqual(['Say what happened.']))
    await waitFor(() =>
      expect(fake.host.pins).toHaveBeenLastCalledWith(OWNER, [
        { n: 1, selector: 'main > div.banner', address: 'http://localhost:5173/refunds' },
      ]),
    )
    expect(screen.queryByRole('textbox', { name: 'Comment on div.banner' })).toBeNull()
  })

  it('stops pointing when Comment is pressed again, and is left with Escape', async () => {
    const fake = fakePages()
    shown(fake.host)
    fake.say(stateOf({ pointing: true }))
    await userEvent.click(within(await screen.findByRole('complementary', { name: 'Page' })).getByRole('button', { name: 'Comment' }))
    expect(fake.host.stopPointing).toHaveBeenCalledWith(OWNER)
    fake.say(stateOf())
    fake.press('comment')
    const box = await screen.findByRole('textbox', { name: 'Comment on div.banner' })
    await userEvent.type(box, 'Never mind{Escape}')
    expect(screen.queryByRole('textbox', { name: 'Comment on div.banner' })).toBeNull()
    expect(commentsOf(DRAFT)).toEqual([])
  })

  it('opens again from its chip, on its element, to change it or take it off', async () => {
    const fake = fakePages()
    shown(fake.host)
    fake.say(stateOf())
    gather(DRAFT, {
      id: 'c1',
      note: 'First',
      on: { kind: 'page', picked: pointed.picked, address: pointed.address, viewport: 'fit' },
      crop: null,
    })
    act(() => pages.reopen(OWNER, 'c1'))
    const box = await screen.findByRole('textbox', { name: 'Comment on div.banner' })
    expect(fake.host.find).toHaveBeenCalledWith(OWNER, 'main > div.banner', 'http://localhost:5173/refunds')
    expect((box as HTMLInputElement | HTMLTextAreaElement).value).toBe('First')
    await userEvent.click(screen.getByRole('button', { name: 'Remove' }))
    expect(commentsOf(DRAFT)).toEqual([])
  })

  it('opens again over the page as it is where its element is gone, and saves what is changed', async () => {
    const fake = fakePages()
    vi.mocked(fake.host.find).mockResolvedValue(null)
    shown(fake.host)
    fake.say(stateOf())
    gather(DRAFT, {
      id: 'c1',
      note: 'First',
      on: { kind: 'page', picked: pointed.picked, address: pointed.address, viewport: 'fit' },
      crop: null,
    })
    act(() => pages.reopen(OWNER, 'c1'))
    const box = await screen.findByRole('textbox', { name: 'Comment on div.banner' })
    await userEvent.clear(box)
    await userEvent.type(box, 'Changed{Enter}')
    await waitFor(() => expect(commentsOf(DRAFT)[0]).toMatchObject({ note: 'Changed', earlier: true }))
  })

  it('starts dictation from anywhere at the page’s own key, where no composer shows', async () => {
    const dictation: DictationHost = {
      state: vi.fn(async () => ({
        platform: 'darwin',
        microphone: 'granted' as const,
        settings: true,
        model: { name: 'Parakeet', ready: true, got: 1, size: 1, downloading: false },
      })),
      allow: vi.fn(async () => true),
      download: vi.fn(async () => {}),
      cancel: vi.fn(async () => {}),
      remove: vi.fn(async () => {}),
      prepare: vi.fn(async () => {}),
      transcribe: vi.fn(async () => ''),
      openSettings: vi.fn(async () => true),
      onEvent: vi.fn(() => () => {}),
    }
    const fake = fakePages()
    const host = fakeHost({ pages: fake.host, dictation })
    shown(fake.host, vi.fn(), host)
    render(
      <ServicesProvider value={servicesFor(fakeClient().client, host)}>
        <LooseDictation projectId={null} />
        <CarriedAtFoot />
      </ServicesProvider>,
    )
    fake.say(stateOf())
    await screen.findByRole('complementary', { name: 'Page' })
    fake.press('dictate')
    await screen.findByRole('group', { name: 'Not placed yet' })
  })

  it('focuses the address at the page’s own key', async () => {
    const fake = fakePages()
    shown(fake.host)
    fake.say(stateOf())
    await screen.findByRole('complementary', { name: 'Page' })
    fake.press('address')
    expect(document.activeElement).toBe(within(panel()).getByRole('textbox', { name: 'Address' }))
  })
})

describe('where an address from a conversation opens', () => {
  const wrapper =
    (host: Host) =>
    ({ children }: { children: ReactNode }) => (
      <ServicesProvider value={servicesFor(fakeClient().client, host)}>{children}</ServicesProvider>
    )

  it('a run’s and a local link’s, beside the conversation, which comes to the front for it', async () => {
    const fake = fakePages()
    const onShow = vi.fn()
    const { result } = renderHook(() => useOpener(OWNER, onShow), { wrapper: wrapper(fakeHost({ pages: fake.host })) })
    act(() => result.current.run('http://localhost:5173/'))
    expect(pages.where(OWNER)).toBe('beside')
    expect(onShow).toHaveBeenCalled()
    expect(fake.host.open).toHaveBeenCalledWith(OWNER, 'http://localhost:5173/')
    await waitFor(() => expect(pages.state(OWNER)?.address).toBe('http://localhost:5173/'))
    expect(result.current.links).toBe('local')
    act(() => result.current.link('http://127.0.0.1:3000/docs'))
    expect(fake.host.open).toHaveBeenCalledWith(OWNER, 'http://127.0.0.1:3000/docs')
  })

  it('by default, a link to the web goes to the person’s browser, not beside the conversation', async () => {
    const fake = fakePages()
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    const { result } = renderHook(() => useOpener(OWNER), { wrapper: wrapper(fakeHost({ pages: fake.host })) })
    act(() => result.current.link('https://github.com/AltharIDE/althar/pull/1'))
    expect(opened).toHaveBeenCalledWith('https://github.com/AltharIDE/althar/pull/1', '_blank', THREAD_LINK_FEATURE)
    expect(fake.host.open).not.toHaveBeenCalled()
  })

  it('where they keep every link beside the conversation, the web opens there too', async () => {
    const fake = fakePages()
    const host = fakeHost({ pages: fake.host })
    await host.setPreference('browserLinks', 'beside')
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    const { result } = renderHook(() => useOpener(OWNER), { wrapper: wrapper(host) })
    await waitFor(() => expect(result.current.links).toBe('beside'))
    act(() => result.current.link('https://althar.ai/changelog'))
    expect(fake.host.open).toHaveBeenCalledWith(OWNER, 'https://althar.ai/changelog')
    expect(opened).not.toHaveBeenCalled()
  })

  it('every link, in the person’s browser where they keep links there; a run’s still beside the conversation', async () => {
    const fake = fakePages()
    const host = fakeHost({ pages: fake.host })
    await host.setPreference('browserLinks', 'outside')
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    const { result } = renderHook(() => useOpener(OWNER), { wrapper: wrapper(host) })
    await waitFor(() => expect(result.current.links).toBe('outside'))
    act(() => result.current.link('https://althar.ai/changelog'))
    expect(opened).toHaveBeenCalledWith('https://althar.ai/changelog', '_blank', THREAD_LINK_FEATURE)
    act(() => result.current.link('http://localhost:5173/'))
    expect(opened).toHaveBeenLastCalledWith('http://localhost:5173/', '_blank', THREAD_LINK_FEATURE)
    expect(fake.host.open).not.toHaveBeenCalled()
    act(() => result.current.run('http://localhost:5173/'))
    expect(fake.host.open).toHaveBeenCalledWith(OWNER, 'http://localhost:5173/')
  })

  it('a run’s on a worker, beside the conversation too, with what the conversation knows of it', async () => {
    const fake = fakePages()
    const project = `proj_${'b2'.repeat(16)}`
    const id = `proc_${'d4'.repeat(16)}`
    const address = workerPreviewAddress(project, id)
    const launch: Launch = {
      id,
      taskId: OWNER,
      runnableId: 'run_1',
      where: 'This task',
      command: 'bun dev',
      url: address,
      shown: 'hermes-box:5173',
      workerId: `wrk_${'3'.repeat(32)}`,
      startedAt: '2026-12-02T21:00:00Z',
      ended: null,
    }
    const again = vi.fn(async () => true)
    const { result } = renderHook(() => useOpener(OWNER, undefined, { launches: [launch], again }), {
      wrapper: wrapper(fakeHost({ pages: fake.host })),
    })
    act(() => result.current.run(address))
    const known = { id, shown: 'hermes-box:5173', taskId: OWNER, runnableId: 'run_1' }
    expect(fake.host.open).toHaveBeenCalledWith(OWNER, address, known)
    // Another's, from what its caller knows of it.
    act(() => result.current.run(workerPreviewAddress(project, `proc_${'f6'.repeat(16)}`), { ...known, id: 'other' }))
    expect(fake.host.open).toHaveBeenLastCalledWith(OWNER, workerPreviewAddress(project, `proc_${'f6'.repeat(16)}`), {
      ...known,
      id: 'other',
    })
    expect(result.current.again).toBe(again)
  })

  it('in the person’s browser where there is no conversation to be beside', () => {
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    const { result } = renderHook(() => useOpener(null), { wrapper: wrapper(fakeHost()) })
    act(() => result.current.run('http://localhost:5173/'))
    expect(opened).toHaveBeenCalledWith('http://localhost:5173/', '_blank')
  })
})

describe('the pages this window shows', () => {
  it('each show in one place, a tab after the others, and remember the conversation they came from', () => {
    pages.place('task_a', 'tab', { kind: 'task', threadId: 'thr_a', draft: 'task:thr_a' })
    pages.place('task_b', 'beside')
    pages.place('proj_c', 'tab', { kind: 'project', projectId: 'proj_c', draft: 'coordinator:proj_c' })
    expect(pages.tabs()).toEqual(['task_a', 'proj_c'])
    pages.place('task_a', 'beside')
    pages.place('task_a', 'tab')
    expect(pages.tabs()).toEqual(['proj_c', 'task_a'])
    expect(pages.originOf('task_a')).toEqual({ kind: 'task', threadId: 'thr_a', draft: 'task:thr_a' })
    pages.hide('task_b')
    expect(pages.where('task_b')).toBeNull()
    // Closed, a page shows nowhere; where it came from stays, for its tab to go back to.
    pages.forget('task_a')
    expect(pages.where('task_a')).toBeNull()
    expect(pages.tabs()).toEqual(['proj_c'])
    expect(pages.originOf('task_a')).toEqual({ kind: 'task', threadId: 'thr_a', draft: 'task:thr_a' })
  })

  it('are heard from main as the window opens, after them, and forgotten as main closes one, its task done', async () => {
    const fake = fakePages()
    const open = stateOf({ address: 'http://localhost:5173/kept' })
    vi.mocked(fake.host.states).mockResolvedValue([open])
    renderHook(() => usePage(OWNER, fake.host))
    await waitFor(() => expect(pages.state(OWNER)).toEqual(open))
    act(() => pages.place(OWNER, 'beside'))
    fake.closed()
    expect(pages.where(OWNER)).toBeNull()
    expect(pages.state(OWNER)).toBeNull()
  })

  it('put a page a lead opened beside its conversation, where the window has no place for it, and leave a place alone', async () => {
    const fake = fakePages()
    renderHook(() => usePage(OWNER, fake.host))
    await waitFor(() => expect(fake.host.states).toHaveBeenCalled())
    expect(pages.where(OWNER)).toBeNull()
    fake.opened()
    expect(pages.where(OWNER)).toBe('beside')
    // The person's own place for it stays: a page they docked into a tab is not pulled back beside.
    pages.place(OWNER, 'tab', { kind: 'task', threadId: 'thr_1', draft: DRAFT })
    fake.opened()
    expect(pages.where(OWNER)).toBe('tab')
    // Another page, never placed in this window, goes beside.
    fake.opened('task_b')
    expect(pages.where('task_b')).toBe('beside')
  })

  it('leave a page the window’s storage said where it shows to main’s word, not to a lead opening it', async () => {
    window.localStorage.setItem('althar.pages', JSON.stringify({ placed: [[OWNER, 'tab']], origins: {} }))
    const fake = fakePages()
    let answer: (states: ReadonlyArray<PageState>) => void = () => {}
    vi.mocked(fake.host.states).mockReturnValue(new Promise((resolve) => (answer = resolve)))
    renderHook(() => usePage(OWNER, fake.host))
    fake.opened()
    expect(pages.where(OWNER)).toBeNull()
    await act(async () => answer([stateOf()]))
    expect(pages.where(OWNER)).toBe('tab')
  })

  it('keep what main said of a page since over what the window asked as it opened', async () => {
    const fake = fakePages()
    let answer: (states: ReadonlyArray<PageState>) => void = () => {}
    vi.mocked(fake.host.states).mockReturnValue(new Promise((resolve) => (answer = resolve)))
    renderHook(() => usePage(OWNER, fake.host))
    fake.say(stateOf({ address: 'http://localhost:5173/now' }))
    await act(async () => answer([stateOf({ address: 'http://localhost:5173/before' })]))
    expect(pages.state(OWNER)?.address).toBe('http://localhost:5173/now')
  })

  it('show again where they were in a window reloaded or opened after them, each main still has', async () => {
    pages.place(OWNER, 'beside')
    pages.place('task_b', 'tab', { kind: 'task', threadId: 'thr_b', draft: 'task:thr_b' })
    pages.place('proj_c', 'tab', { kind: 'project', projectId: 'proj_c', draft: 'coordinator:proj_c' })
    // The window reloads: nothing of it stays but what its storage kept.
    forgetPages()
    const fake = fakePages()
    let answer: (states: ReadonlyArray<PageState>) => void = () => {}
    vi.mocked(fake.host.states).mockReturnValue(new Promise((resolve) => (answer = resolve)))
    renderHook(() => usePage(OWNER, fake.host))
    // Where each came from is there at once, for a tab's address to open; where each shows waits for main's word.
    expect(pages.originOf('task_b')).toEqual({ kind: 'task', threadId: 'thr_b', draft: 'task:thr_b' })
    expect(pages.where(OWNER)).toBeNull()
    expect(pages.waking('task_b')).toBe(true)
    // Main still has two: the project's closed as Althar quit.
    await act(async () => answer([stateOf(), stateOf({ owner: 'task_b' })]))
    expect(pages.where(OWNER)).toBe('beside')
    expect(pages.tabs()).toEqual(['task_b'])
    expect(pages.waking('task_b')).toBe(false)
    expect(storedFrom(window.localStorage.getItem('althar.pages'))).toEqual({
      placed: [
        [OWNER, 'beside'],
        ['task_b', 'tab'],
      ],
      origins: { task_b: { kind: 'task', threadId: 'thr_b', draft: 'task:thr_b' } },
    })
  })

  it('stay where the person placed or hid them while main was asked, and show nowhere where main can’t say', async () => {
    pages.place(OWNER, 'tab', { kind: 'task', threadId: 'thr_1', draft: DRAFT })
    pages.place('task_b', 'beside')
    forgetPages()
    const fake = fakePages()
    let answer: (states: ReadonlyArray<PageState>) => void = () => {}
    vi.mocked(fake.host.states).mockReturnValue(new Promise((resolve) => (answer = resolve)))
    const before = renderHook(() => usePage(OWNER, fake.host))
    act(() => pages.place(OWNER, 'beside'))
    await act(async () => answer([stateOf(), stateOf({ owner: 'task_b' })]))
    expect(pages.where(OWNER)).toBe('beside')
    expect(pages.tabs()).toEqual([])

    // A window has one main to hear: the one before goes as the window reloads.
    before.unmount()
    forgetPages()
    const failing = fakePages()
    vi.mocked(failing.host.states).mockRejectedValue(new Error('No main'))
    renderHook(() => usePage(OWNER, failing.host))
    await waitFor(() => expect(pages.waking(OWNER)).toBe(false))
    expect(pages.where(OWNER)).toBeNull()
    expect(pages.where('task_b')).toBeNull()
  })

  it('take up only what reads as it should from the window’s storage', () => {
    const none = { placed: [], origins: {} }
    expect(storedFrom(null)).toEqual(none)
    expect(storedFrom('{not json')).toEqual(none)
    expect(storedFrom('[]')).toEqual(none)
    const task = { kind: 'task', threadId: 'thr_a', draft: 'task:thr_a' }
    const project = { kind: 'project', projectId: 'proj_c', draft: 'coordinator:proj_c' }
    const raw = JSON.stringify({
      placed: [['task_a', 'tab'], ['task_b', 'floating'], [3, 'beside'], 'proj_c', ['proj_c', 'beside']],
      origins: { task_a: task, task_b: { kind: 'task', draft: 'x' }, proj_c: project, task_d: null },
    })
    expect(storedFrom(raw)).toEqual({
      placed: [
        ['task_a', 'tab'],
        ['proj_c', 'beside'],
      ],
      origins: { task_a: task, proj_c: project },
    })
  })

  it('hand a comment to open again to the page that takes it, once', () => {
    pages.reopen('task_a', 'c1')
    expect(pages.reopenWaiting('task_a')).toBe('c1')
    expect(pages.takeReopen('task_a')).toBe('c1')
    expect(pages.takeReopen('task_a')).toBeNull()
  })
})

describe('a page’s tab, the window reloaded on it', () => {
  /** The app's window on a page's tab, as it reloads: its storage kept the tab, and main answers when the test says. */
  const reloadedOn = () => {
    window.localStorage.setItem(
      'althar.pages',
      JSON.stringify({ placed: [[OWNER, 'tab']], origins: { [OWNER]: { kind: 'task', threadId: 'thr_1', draft: DRAFT } } }),
    )
    const fake = fakePages()
    let answer: (states: ReadonlyArray<PageState>) => void = () => {}
    vi.mocked(fake.host.states).mockReturnValue(new Promise((resolve) => (answer = resolve)))
    const { client } = fakeClient()
    const services = servicesFor(client, fakeHost({ pages: fake.host }))
    const thread = createRoute({ getParentRoute: () => rootRoute, path: '/threads/$threadId', component: () => <p>The thread</p> })
    const router = createRouter({
      routeTree: rootRoute.addChildren([pageRoute, thread]),
      history: createMemoryHistory({ initialEntries: [`/pages/${OWNER}`] }),
      context: { client, cache: services.cache, synced: services.synced },
    })
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    return { router, answer: (states: ReadonlyArray<PageState>) => act(async () => answer(states)) }
  }

  it('shows the page again in its tab once main says it still has it, going nowhere meanwhile', async () => {
    const { router, answer } = reloadedOn()
    await waitFor(() => expect(router.state.location.pathname).toBe(`/pages/${OWNER}`))
    expect(screen.queryByRole('complementary', { name: 'Page' })).toBeNull()
    await answer([stateOf({ title: 'Refunds' })])
    expect(await screen.findByRole('complementary', { name: 'Page' })).toBeTruthy()
    expect(router.state.location.pathname).toBe(`/pages/${OWNER}`)
  })

  it('tells main the page shows in a tab', async () => {
    window.localStorage.setItem(
      'althar.pages',
      JSON.stringify({ placed: [[OWNER, 'tab']], origins: { [OWNER]: { kind: 'task', threadId: 'thr_1', draft: DRAFT } } }),
    )
    const fake = fakePages()
    vi.mocked(fake.host.states).mockResolvedValue([stateOf()])
    const { client } = fakeClient()
    const services = servicesFor(client, fakeHost({ pages: fake.host }))
    const router = createRouter({
      routeTree: rootRoute.addChildren([pageRoute]),
      history: createMemoryHistory({ initialEntries: [`/pages/${OWNER}`] }),
      context: { client, cache: services.cache, synced: services.synced },
    })
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    await waitFor(() => expect(fake.host.show).toHaveBeenCalledWith(OWNER, expect.objectContaining({ width: PLACE.width }), 'tab'))
  })

  it('goes back to the conversation it came from where main no longer has it', async () => {
    const { router, answer } = reloadedOn()
    await waitFor(() => expect(router.state.location.pathname).toBe(`/pages/${OWNER}`))
    await answer([])
    await waitFor(() => expect(router.state.location.pathname).toBe('/threads/thr_1'))
    expect(screen.queryByRole('complementary', { name: 'Page' })).toBeNull()
  })
})

describe('what is over the page', () => {
  const place = { x: 640, y: 120, width: 640, height: 700 }
  const drawnAt = (element: HTMLElement, x: number, y: number) =>
    vi
      .spyOn(element, 'getBoundingClientRect')
      .mockReturnValue({ x, y, width: 200, height: 100, left: x, top: y, right: x + 200, bottom: y + 100 } as DOMRect)

  it('is a popover, a menu, a tooltip or a dialog drawn over its place, not the app itself nor an empty container a portal left', () => {
    const root = document.createElement('div')
    const empty = document.createElement('div')
    vi.spyOn(empty, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 0,
      width: 1280,
      height: 840,
      left: 0,
      top: 0,
      right: 1280,
      bottom: 840,
    } as DOMRect)
    const wrapper = document.createElement('div')
    wrapper.setAttribute('data-radix-popper-content-wrapper', '')
    document.body.append(root, empty, wrapper)
    drawnAt(root, 700, 200)
    drawnAt(wrapper, 100, 100)
    expect(coveredNow(root, place)).toBe(false)
    drawnAt(wrapper, 700, 300)
    expect(coveredNow(root, place)).toBe(true)
    wrapper.remove()
    const dialog = document.createElement('div')
    dialog.setAttribute('role', 'dialog')
    empty.append(dialog)
    drawnAt(dialog, 800, 400)
    expect(coveredNow(root, place)).toBe(true)
    root.remove()
    empty.remove()
  })
})
