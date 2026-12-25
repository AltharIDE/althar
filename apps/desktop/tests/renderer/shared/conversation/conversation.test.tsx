import { act, renderHook, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { Activity, type ReactNode } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { CanvasSummary, CoordinatorSnapshot, SessionSummary, ThreadGoal, ThreadSnapshot } from '@althar/contracts'
import { Room } from '@althar/ui/foundations'

import type { Client } from '../../../../src/renderer/data/client'
import { keys } from '../../../../src/renderer/data/reads'
import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { useBoard } from '../../../../src/renderer/features/board/useBoard'
import { ArtifactRoom } from '../../../../src/renderer/features/canvases/ArtifactRoom'
import { useConnections } from '../../../../src/renderer/features/connections/useConnections'
import { ProjectView } from '../../../../src/renderer/features/project/ProjectView'
import { useProject } from '../../../../src/renderer/features/project/useProject'
import { useTask } from '../../../../src/renderer/features/task/useTask'
import { forgetComments } from '../../../../src/renderer/shared/composer/comments'
import { useComposer } from '../../../../src/renderer/shared/conversation/useComposer'
import { type Lead, type Saying, useLead } from '../../../../src/renderer/shared/conversation/useLead'
import { draftOf, forgetDrafts, setDraftDictated, setDraftFiles, setDraftText } from '../../../../src/renderer/shared/composer/drafts'
import type { Choice } from '../../../../src/renderer/shared/models/models'
import { useAttachments } from '../../../../src/renderer/shared/composer/useAttachments'
import { changed, coordinatorSnapshot, fakeClient, fakeHost, items, NOW, snapshot } from '../../../fixtures'
import { servicesFor, storeSettled, useSettingsOf, withServices } from '../../../render'

/*
 * The one conversation model every thread with a composer stands on
 * (shared/conversation), on its own where its screens can't press on cue: who
 * leads it, as the picker says it, while a switch to another agent is on its
 * way (cb1d6b08); what its composer gives back where Althar doesn't take a
 * message; and what the coordinator's conversation does now as a task's
 * does, where the two copies had drifted. Then the switch's race on the one
 * screen whose tests don't have it: an artifact's chat, beside the task's
 * (apps/desktop/tests/renderer/features/task/task.test.tsx) and the coordinator's (apps/desktop/tests/renderer/features/project/projectRoom.test.tsx).
 */

afterEach(() => {
  forgetDrafts()
  forgetComments()
})

/** A lead on the thread, Claude Code on Opus, high. */
const held: SessionSummary = { ...snapshot().session!, held: true }
const codex: Choice = { agentId: 'codex', model: 'gpt-5.2-codex', effort: null }

/** What the person says, on its way, as the composer does with it (useComposer). */
const sayOf = (result: { readonly current: Lead }) => {
  let saying: Saying | undefined
  act(() => {
    saying = result.current.say()
  })
  if (saying === undefined) throw new Error('Nothing was said')
  return saying
}

/** Who leads a conversation holding `session` at first, with the model's `choose` (useConversation) a fake. */
const leading = (session: SessionSummary | null) => {
  const choose = vi.fn(async (_choice: Choice) => true)
  const view = renderHook(({ now }: { now: SessionSummary | null }) => useLead(now, choose), { initialProps: { now: session } })
  return { ...view, choose }
}

describe('who leads a conversation', () => {
  it('keeps the agent taking over while its switch is on its way, moves the last pick made on it then as it lands, and switches once', () => {
    const { result, choose } = leading(held)
    // Another agent's model, picked while the lead is on: it waits for what the person says next.
    act(() => result.current.choose(codex))
    expect(result.current.waiting).toEqual(codex)
    const saying = sayOf(result)
    expect(saying.to).toEqual(codex)
    // Its switch on its way: the picker says the agent taking over, not the one going out.
    expect(result.current.leading).toEqual(codex)
    // Picks on it meanwhile wait for it, the last standing, and are shown at once; none goes to the lead going out.
    act(() => result.current.choose({ ...codex, effort: 'high' }))
    act(() => result.current.choose({ ...codex, effort: 'extra-high' }))
    expect(result.current.leading).toEqual({ ...codex, effort: 'extra-high' })
    expect(choose).not.toHaveBeenCalled()
    // Said again meanwhile, it is no second switch.
    expect(sayOf(result).to).toBeNull()
    expect(choose).not.toHaveBeenCalled()
    // Althar has it: the last pick made on it meanwhile is moved to, once.
    act(() => saying.kept())
    expect(choose).toHaveBeenCalledTimes(1)
    expect(choose).toHaveBeenCalledWith({ ...codex, effort: 'extra-high' })
  })

  it('gives back the last pick made on the agent taking over where its switch didn’t go', () => {
    const { result, choose } = leading(held)
    act(() => result.current.choose(codex))
    const saying = sayOf(result)
    act(() => result.current.choose({ ...codex, effort: 'low' }))
    act(() => saying.back())
    // Not the pick sent, but the one made since: the person's last word on who takes over.
    expect(result.current.waiting).toEqual({ ...codex, effort: 'low' })
    expect(choose).not.toHaveBeenCalled()
  })

  it('spends a pick made with no lead once a lead is on, and an agent picked to take over once the lead stops', () => {
    const { result, rerender } = leading(null)
    act(() => result.current.choose({ agentId: 'claude-code', model: 'sonnet', effort: null }))
    expect(result.current.picked).toEqual({ agentId: 'claude-code', model: 'sonnet', effort: null })
    // The lead it started is on: the picker says the lead as the runtime has it from here, never the pick made before.
    rerender({ now: held })
    expect(result.current.picked).toBeNull()
    act(() => result.current.choose(codex))
    expect(result.current.waiting).toEqual(codex)
    // The lead stops, and starts again: the agent picked to take over from the one that stopped doesn't come back with it.
    rerender({ now: { ...held, held: false } })
    rerender({ now: held })
    expect(result.current.waiting).toBeNull()
  })

  it('moves a pick to the session taking the thread over after the one going out let it go', () => {
    const { result, choose } = leading({ ...held, held: false, handover: true, nextLead: { ...codex, effort: null } })
    expect(result.current.taking).toEqual(codex)
    act(() => result.current.choose({ ...codex, effort: 'high' }))
    expect(choose).toHaveBeenCalledWith({ ...codex, effort: 'high' })
    expect(result.current.leading).toEqual({ ...codex, effort: 'high' })
  })
})

describe('what a conversation’s composer gives back', () => {
  const DRAFT = 'thread:th-composer'
  const composing = (
    said: (words: string) => Promise<boolean>,
    client: Client = fakeClient().client,
    session: SessionSummary | null = held,
    agentId: string | null = session?.agentId ?? null,
  ) => {
    const handOver = vi.fn(async () => true)
    const services = servicesFor(client)
    const view = renderHook(
      () => {
        const images = useAttachments(DRAFT, fakeHost())
        const lead = useLead(session, async () => true)
        return useComposer(
          DRAFT,
          images,
          lead,
          { takeBack: () => true, sendQueuedNow: () => undefined, handOver },
          { threadId: 'th-composer', session, agentId },
        )
      },
      { wrapper: ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider> },
    )
    // What its draft kept is read first: nothing is sent without it.
    const send = async (now = false) => {
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 0))
      })
      return act(async () =>
        view.result.current.submit(draftOf(DRAFT).text, now, {
          receiver: { name: 'Claude Code', takes: true },
          deliver: (words) => said(words),
        }),
      )
    }
    return { ...view, send, handOver }
  }
  const write = () =>
    act(() => {
      setDraftText(DRAFT, 'Read this')
      setDraftDictated(DRAFT, true)
      setDraftFiles(DRAFT, () => [
        {
          id: 'f1',
          name: 'notes.txt',
          ready: {
            sent: { grant: 'grant_1' },
            attached: { id: 'grant_1', name: 'notes.txt', kind: 'file', mediaType: null, bytes: 12, entries: null, path: '' },
          },
        },
      ])
    })

  it('puts a message Althar didn’t take back as it was: its words, then its files, and its being dictated', async () => {
    const said = vi.fn(async (_words: string) => false)
    const { send } = composing(said)
    write()
    await send()
    expect(said).toHaveBeenCalledWith('Read this')
    await waitFor(() => expect(draftOf(DRAFT).text).toBe('Read this'))
    const back = draftOf(DRAFT)
    expect(back.files).toEqual([expect.objectContaining({ name: 'notes.txt' })])
    expect(back.dictated).toBe(true)
  })

  it('lists the skills and commands its agent has, and sends each picked as the agent names it, giving it back as written', async () => {
    const listAgentCommands = vi.fn(async () => ({
      started: true,
      said: true,
      commands: [
        { name: 'review', said: '$review', description: 'Review the change', skill: true },
        { name: 'init', said: '/init', skill: false },
      ],
    }))
    const said = vi.fn(async (_words: string) => false)
    const codexHeld = { ...held, agentId: 'codex', agentName: 'Codex' }
    const { result, send } = composing(said, fakeClient({ listAgentCommands }).client, codexHeld)
    await waitFor(() =>
      expect(result.current.picks[0]?.picks.map((one) => `${one.group}: ${one.name}`)).toEqual([
        'Skills: review',
        'Codex’s commands: init',
      ]),
    )
    expect(listAgentCommands).toHaveBeenCalledWith({ threadId: 'th-composer', agentId: 'codex' })
    expect(result.current.picks[0]?.note).toBeUndefined()
    act(() => setDraftText(DRAFT, '/review the change, then /init and/or /reviewer'))
    await send()
    expect(said).toHaveBeenCalledWith('$review the change, then /init and/or /reviewer')
    await waitFor(() => expect(draftOf(DRAFT).text).toBe('/review the change, then /init and/or /reviewer'))
  })

  it('says its agent hasn’t started yet where the skills listed are those found in its folders', async () => {
    const listAgentCommands = vi.fn(async () => ({
      started: false,
      said: false,
      commands: [{ name: 'review', said: '/review', skill: true }],
    }))
    // No session on the thread: a new conversation, or one whose agent stopped. The picker's agent is asked for all the same.
    const { result } = composing(async () => true, fakeClient({ listAgentCommands }).client, null, 'claude-code')
    await waitFor(() => expect(result.current.picks[0]?.note).toBe('Claude Code hasn’t started yet. These are the skills in your folders.'))
    expect(listAgentCommands).toHaveBeenCalledWith({ threadId: 'th-composer', agentId: 'claude-code' })
    expect(result.current.picks[0]?.picks.map((one) => one.name)).toEqual(['review'])
  })

  it('leaves the composer empty once Althar has it', async () => {
    const { send } = composing(async () => true)
    write()
    await send()
    await waitFor(() => expect(draftOf(DRAFT).files).toEqual([]))
    expect(draftOf(DRAFT).text).toBe('')
  })
})

/** A deferred answer: given when the test says. */
const deferred = <A,>() => {
  let give: (value: A) => void = () => {}
  const promise = new Promise<A>((resolve) => (give = resolve))
  return { promise, give }
}

const coordinatorOf = (client: Client, mode: () => 'visible' | 'hidden' = () => 'visible') => {
  const services = servicesFor(client)
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ServicesProvider value={services}>
      <Activity mode={mode()}>{children}</Activity>
    </ServicesProvider>
  )
  return renderHook(() => useProject('p1'), { wrapper })
}

const coordinatorSession = { ...held, id: 'sc', model: null, effort: null }

describe('the coordinator’s conversation, as a task’s is', () => {
  it('holds a pick as the last until the newest read of its head has landed, not only the one it began', async () => {
    const heads: Array<(snapshot: CoordinatorSnapshot) => void> = []
    const read = coordinatorSnapshot({ session: coordinatorSession })
    const { client, emit } = fakeClient({
      getCoordinator: vi.fn(({ limit }: { readonly limit?: number }) =>
        limit === 0 ? new Promise<CoordinatorSnapshot>((resolve) => heads.push(resolve)) : Promise.resolve(read),
      ),
    })
    const { result } = coordinatorOf(client)
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    let done = false
    act(() => void result.current.choose({ agentId: 'claude-code', model: 'opus', effort: null }).then(() => (done = true)))
    await waitFor(() => expect(heads).toHaveLength(1))
    // Its session changes as the runtime takes the pick: a read of its head begins after the one the pick began.
    act(() => emit(changed('provider_session', 'sc', 'thc')))
    await waitFor(() => expect(heads).toHaveLength(2))
    await act(async () => heads[0]?.(read))
    expect(done).toBe(false)
    await act(async () => heads[1]?.(read))
    await waitFor(() => expect(done).toBe(true))
  })

  it('says Try again is on its way as a send is, until its head is read again after it', async () => {
    const answer = deferred<void>()
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ session: coordinatorSession })),
      tryAgain: vi.fn(() => answer.promise),
    })
    const { result } = coordinatorOf(client)
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    act(() => void result.current.tryAgain())
    expect(result.current.pending).toBe(true)
    await act(async () => answer.give())
    await waitFor(() => expect(result.current.pending).toBe(false))
  })

  it('catches up as its kept screen shows again, having heard nothing while hidden', async () => {
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => coordinatorSnapshot()) })
    let mode: 'visible' | 'hidden' = 'visible'
    const { result, rerender } = coordinatorOf(client, () => mode)
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    mode = 'hidden'
    rerender()
    act(() => emit(changed('thread_item', 'i9', 'thc')))
    vi.mocked(client.getCoordinator).mockClear()
    mode = 'visible'
    rerender()
    await waitFor(() => expect(client.getCoordinator).toHaveBeenCalledWith({ projectId: 'p1' }))
  })
})

function Project() {
  return (
    <ProjectView
      model={useProject('p1')}
      board={useBoard('p1')}
      connections={useConnections()}
      settings={useSettingsOf('p1')}
      onTask={vi.fn()}
      room={Room.Talk}
    />
  )
}

/** A task's model, its thread read and its heads answered when the test says (`heads`). */
const taskOf = (read: ThreadSnapshot, overrides: Parameters<typeof fakeClient>[0] = {}) => {
  const heads: Array<(snapshot: ThreadSnapshot) => void> = []
  const fake = fakeClient({
    getThread: vi.fn(({ limit }: { readonly limit?: number }) =>
      limit === 0 ? new Promise<ThreadSnapshot>((resolve) => heads.push(resolve)) : Promise.resolve(read),
    ),
    ...overrides,
  })
  const services = servicesFor(fake.client)
  const wrapper = ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>
  return { ...fake, ...renderHook(() => useTask('th1'), { wrapper }), heads, services }
}

/** A goal the task works toward, as its head says it. */
const goal = (status: ThreadGoal['status']): ThreadGoal => ({
  revision: 1,
  objective: 'Ship the retry',
  status,
  rounds: 1,
  roundLimit: 10,
  progress: null,
  detail: null,
  waiting: false,
})

describe('a task’s own presses beside its conversation’s', () => {
  it('keeps what a press of the task’s own shows while a message sent before it is confirmed', async () => {
    const read = snapshot()
    const { result, heads } = taskOf(read, { setTaskAllowEverything: vi.fn(() => deferred<void>().promise) })
    await waitFor(() => expect(result.current.snapshot).not.toBeNull())
    act(() => void result.current.send('Carry on.'))
    // Althar has it, and its head is read again after it.
    await waitFor(() => expect(heads).toHaveLength(1))
    act(() => void result.current.setAllowEverything(true))
    expect(result.current.snapshot?.task.allowEverything.task).toBe(true)
    // The message's read lands while the switch's call is still out: the switch stays on.
    await act(async () => heads[0]?.(read))
    expect(result.current.snapshot?.task.allowEverything.task).toBe(true)
  })

  it('keeps a Stop’s goal paused where an interrupt made while it goes fails', async () => {
    const read = snapshot({ task: { ...snapshot().task, goal: goal('active') } })
    const { result } = taskOf(read, {
      stopTask: vi.fn(() => deferred<void>().promise),
      interrupt: vi.fn(async () => {
        throw new Error('The lead didn’t stop.')
      }),
    })
    await waitFor(() => expect(result.current.snapshot).not.toBeNull())
    act(() => void result.current.stop())
    expect(result.current.snapshot?.task.goal?.status).toBe('paused')
    act(() => void result.current.interrupt())
    // The interrupt is taken back; the Stop, still on its way, isn't.
    await waitFor(() => expect(result.current.error).not.toBeNull())
    expect(result.current.snapshot?.task.goal?.status).toBe('paused')
  })

  it('keeps a goal resumed after an interrupt while the resume goes, as the interrupt is confirmed', async () => {
    const read = snapshot({ task: { ...snapshot().task, goal: goal('active') } })
    const { result, heads } = taskOf(read, { setThreadGoal: vi.fn(() => deferred<null>().promise) })
    await waitFor(() => expect(result.current.snapshot).not.toBeNull())
    act(() => void result.current.interrupt())
    await waitFor(() => expect(heads).toHaveLength(1))
    expect(result.current.snapshot?.task.goal?.status).toBe('paused')
    act(() => void result.current.setGoal({ action: 'resume' }))
    expect(result.current.snapshot?.task.goal?.status).toBe('active')
    // The interrupt is confirmed by a read that has the goal paused: the resume, made after it, still shows.
    await act(async () => heads[0]?.({ ...read, task: { ...read.task, goal: goal('paused') } }))
    expect(result.current.snapshot?.task.goal?.status).toBe('active')
  })
})

/**
 * A task's model whose screen goes to another thread in place, as no screen does today (each is made for its thread): its
 * threads read whole at once, their heads answered when the test says (`heads`).
 */
const movingTask = (threads: Readonly<Record<string, ThreadSnapshot>>, overrides: Parameters<typeof fakeClient>[0] = {}) => {
  const heads: Array<{ readonly threadId: string; readonly give: (snapshot: ThreadSnapshot) => void }> = []
  const fake = fakeClient({
    getThread: vi.fn(({ threadId, limit }: { readonly threadId: string; readonly limit?: number }) =>
      limit === 0
        ? new Promise<ThreadSnapshot>((give) => heads.push({ threadId, give }))
        : Promise.resolve(threads[threadId] ?? snapshot({ threadId })),
    ),
    ...overrides,
  })
  const services = servicesFor(fake.client)
  const wrapper = ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>
  const view = renderHook(({ threadId }: { threadId: string }) => useTask(threadId), { wrapper, initialProps: { threadId: 'th1' } })
  const held = (threadId: string) => services.cache.getQueryData<ThreadSnapshot>(keys.thread(threadId))
  return { ...fake, ...view, heads, held, services }
}

describe('a conversation whose screen goes to another thread while its reads are out', () => {
  const first = snapshot()
  const second = snapshot({ threadId: 'th2', task: { ...snapshot().task, id: 't2', title: 'Another' } })
  const threads = { th1: first, th2: second }
  const elsewhere = async (view: ReturnType<typeof movingTask>) => {
    view.rerender({ threadId: 'th2' })
    await waitFor(() => expect(view.result.current.snapshot?.threadId).toBe('th2'))
  }

  it('puts an item read for the thread it left in that thread, not the one it shows', async () => {
    const read = deferred<ThreadSnapshot>()
    const view = movingTask(threads)
    await waitFor(() => expect(view.result.current.snapshot).not.toBeNull())
    // The store reads the thread's items again as one changes, and has its answer once the screen shows another.
    const reading = vi.mocked(view.client.getThread).getMockImplementation()
    vi.mocked(view.client.getThread).mockImplementation(async (ask) =>
      ask.threadId === 'th1' && ask.limit === undefined ? read.promise : reading!(ask),
    )
    const asked = () =>
      vi.mocked(view.client.getThread).mock.calls.filter(([ask]) => ask.threadId === 'th1' && ask.limit === undefined).length
    const before = asked()
    act(() => view.emit(changed('thread_item', 'i9', 'th1')))
    await waitFor(() => expect(asked()).toBe(before + 1))
    await elsewhere(view)
    await act(async () => read.give({ ...first, items: [...first.items, { ...items.says('Done.'), id: 'i9' }] }))
    // The store has it in the thread it left, there when the screen is back; the one it shows has nothing of it.
    expect(
      view.services.synced.screens
        .thread('th1')
        .getSnapshot()
        .items.map((item) => item.id),
    ).toContain('i9')
    expect(view.held('th2')?.items.map((item) => item.id)).not.toContain('i9')
  })

  it('reads no head of the thread it shows for a press made on the one it left, answered after', async () => {
    const answer = deferred<void>()
    const view = movingTask(threads, { compactContext: vi.fn(() => answer.promise) })
    await waitFor(() => expect(view.result.current.snapshot).not.toBeNull())
    act(() => void view.result.current.compact())
    await elsewhere(view)
    await act(async () => answer.give())
    await act(async () => {
      for (const head of view.heads) head.give(threads[head.threadId as keyof typeof threads])
    })
    expect(view.heads.map((head) => head.threadId)).not.toContain('th2')
    expect(view.held('th1')?.task.id).toBe('t1')
  })

  it('reads the thread it left whole into nothing of the one it shows, where a head of it says it was rewritten', async () => {
    const view = movingTask(threads)
    await waitFor(() => expect(view.result.current.snapshot).not.toBeNull())
    act(() => view.emit(changed('task', 't1', 'th1')))
    await waitFor(() => expect(view.heads).toHaveLength(1))
    await elsewhere(view)
    // The one it shows read, by its screen and by the store for its items.
    await waitFor(() => expect(view.services.synced.screens.thread('th2').getSnapshot().held.read).toBe(true))
    const second = () => vi.mocked(view.client.getThread).mock.calls.filter(([asked]) => asked.threadId === 'th2').length
    const read = second()
    // An undo rewrote the thread it left: its head says so as it lands, now that the screen shows another.
    await act(async () => view.heads[0]?.give({ ...first, conversationVersion: 2 }))
    expect(view.held('th1')?.threadId).toBe('th1')
    expect(second()).toBe(read)
  })
})

describe('a thread the store read before its screen’s own read landed', () => {
  it('shows the store’s items over the read as it lands, though the store moves no more', async () => {
    const now = snapshot({ items: [items.says('One.', 'claude-code', 'i1'), items.says('Two.', 'claude-code', 'i2')] })
    const fake = fakeClient({ getThread: vi.fn(async () => now) })
    const services = servicesFor(fake.client)
    // The store reads it first, as a place the window opens on is read ahead.
    await act(() => services.synced.readAhead({ of: 'items', threadId: 'th1' }))
    // The screen's own read was begun before Two, and lands after.
    vi.mocked(fake.client.getThread).mockImplementation(async () => ({ ...now, items: [now.items[0]!] }))
    const wrapper = ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>
    const view = renderHook(() => useTask('th1'), { wrapper })
    await waitFor(() => expect(view.result.current.snapshot?.items.map((item) => item.id)).toEqual(['i1', 'i2']))
  })
})

describe('a task’s thread rewritten while what it reads is out, as the coordinator’s is', () => {
  /** The window holds the thread as an undo rewrote it, the same items in it: what was read before is of another thread. */
  const rewritten = (view: ReturnType<typeof movingTask>, thread: ThreadSnapshot) =>
    act(() => {
      view.services.cache.setQueryData(keys.thread('th1'), { ...thread, conversationVersion: 2 })
    })

  it('takes nothing the store read of the thread before it was rewritten, until the store reads it as rewritten', async () => {
    const thread = snapshot({
      items: [items.says('One.', 'claude-code', 'i1'), items.says('Two.', 'claude-code', 'i9')],
      conversationVersion: 1,
    })
    const view = movingTask({ th1: thread })
    await waitFor(() => expect(view.result.current.snapshot?.items.map((item) => item.id)).toEqual(['i1', 'i9']))
    rewritten(view, { ...thread, items: [thread.items[0]!] })
    // What the store reads again is of the thread before the rewrite: Two doesn't come back.
    act(() => view.emit(changed('thread_item', 'i1', 'th1')))
    await storeSettled(view.services, view.cursor(), { threadId: 'th1' })
    expect(view.held('th1')?.items.map((item) => item.id)).toEqual(['i1'])
    // Read as rewritten, it is the thread's.
    const now = { ...thread, items: [thread.items[0]!, items.says('Three.', 'claude-code', 'i10')], conversationVersion: 2 }
    vi.mocked(view.client.getThread).mockImplementation(async ({ limit }) => (limit === 0 ? deferred<ThreadSnapshot>().promise : now))
    act(() => view.emit(changed('thread_item', 'i10', 'th1')))
    await waitFor(() => expect(view.held('th1')?.items.map((item) => item.id)).toEqual(['i1', 'i10']))
  })

  it('drops a page of earlier items read across a rewrite, though it came back of the thread as rewritten', async () => {
    const page = deferred<ThreadSnapshot>()
    const thread = snapshot({ items: [items.says('Later.', 'claude-code', 'later')], earlier: true, conversationVersion: 1 })
    const view = movingTask(
      { th1: thread },
      {
        getThread: vi.fn(({ limit, before }: { readonly limit?: number; readonly before?: number }) =>
          before !== undefined ? page.promise : limit === 0 ? deferred<ThreadSnapshot>().promise : Promise.resolve(thread),
        ),
      },
    )
    await waitFor(() => expect(view.result.current.snapshot).not.toBeNull())
    act(() => void view.result.current.loadEarlier().catch(() => undefined))
    await waitFor(() => expect(view.client.getThread).toHaveBeenCalledWith(expect.objectContaining({ before: thread.items[0]?.sequence })))
    rewritten(view, thread)
    await act(async () =>
      page.give({ ...thread, items: [items.says('Earlier.', 'claude-code', 'earlier')], earlier: false, conversationVersion: 2 }),
    )
    expect(view.held('th1')?.items.map((item) => item.id)).toEqual(['later'])
  })
})

describe('the model picked for the coordinator while it doesn’t run', () => {
  it('isn’t picked again once the coordinator it started was moved to another model and stopped', async () => {
    const stopped = (model: string) =>
      coordinatorSnapshot({
        suggested: { agentId: 'claude-code', agentName: 'Claude Code', model, effort: null, available: true },
      })
    let current = stopped('opus')
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => current) })
    withServices(<Project />, client)
    const pick = async (from: RegExp, model: string) => {
      await userEvent.click(await screen.findByRole('button', { name: from }))
      await userEvent.click(screen.getByRole('button', { name: /All models/ }))
      await userEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: `Use ${model}` }))
    }
    // No coordinator running: the person picks Sonnet, and what they say starts it on Sonnet.
    await pick(/^Coordinator: Claude Opus/, 'Claude Sonnet')
    await userEvent.type(screen.getByRole('textbox', { name: 'Tell the coordinator something' }), 'Plan it.{Enter}')
    await waitFor(() => expect(client.startSession).toHaveBeenCalledWith({ threadId: 'thc', agentId: 'claude-code', model: 'sonnet' }))

    // It runs on Sonnet; the person moves it to Opus, which the runtime takes.
    current = coordinatorSnapshot({ session: { ...coordinatorSession, model: 'sonnet' } })
    act(() => emit(changed('provider_session', 'sc', 'thc')))
    await pick(/^Coordinator: Claude Sonnet/, 'Claude Opus')
    await waitFor(() => expect(client.setModel).toHaveBeenCalledWith({ threadId: 'thc', agentId: 'claude-code', model: 'opus' }))

    // It stops, having run on Opus last, as the runtime says.
    current = stopped('opus')
    act(() => emit(changed('provider_session', 'sc', 'thc')))
    // What the person says next starts it on Opus, not on the Sonnet picked before it ran.
    expect(await screen.findByRole('button', { name: /^Coordinator: Claude Opus/ })).toBeTruthy()
    vi.mocked(client.startSession).mockClear()
    await userEvent.type(screen.getByRole('textbox', { name: 'Tell the coordinator something' }), 'Go on.{Enter}')
    await waitFor(() => expect(client.startSession).toHaveBeenCalled())
    expect(client.startSession).toHaveBeenLastCalledWith({ threadId: 'thc', agentId: 'claude-code', model: 'opus' })
  })
})

describe('an artifact’s chat while another agent takes it over', () => {
  const CANVAS = `cnv_${'c3'.repeat(16)}`
  const PROJECT = 'p1'
  const artifact: CanvasSummary = {
    id: CANVAS,
    projectId: PROJECT,
    name: 'sign-in-flow',
    group: null,
    latest: {
      number: 1,
      base: null,
      title: 'Sign-in flow',
      kind: 'markdown',
      entry: 'README.md',
      manifest: '1'.repeat(64),
      entrySha256: 'e'.repeat(64),
      note: null,
      files: 1,
      bytes: 12,
      by: { role: 'chat', taskId: 't1', taskTitle: null },
      at: NOW,
    },
    versions: 1,
    openComments: 0,
    archived: false,
    chat: { taskId: 't1', threadId: 'th1' },
  }

  it('keeps the agent taking over in its picker while the switch is on its way, moves a pick made then to it, and switches once', async () => {
    const base: ThreadSnapshot = snapshot({ items: [items.says('Here it is.')] })
    let landed = false
    // Once the runtime has the switch, the thread says Codex takes over, as the runtime does the moment the lead going out lets go.
    const taking = (): ThreadSnapshot => ({
      ...base,
      session: { ...base.session!, held: false, handover: true, nextLead: { agentId: 'codex', model: 'gpt-5.2-codex', effort: null } },
    })
    const { client } = fakeClient({
      getThread: vi.fn(async () => (landed ? taking() : base)),
      getCanvas: vi.fn(async () => ({ summary: artifact, versions: [artifact.latest], comments: [] })),
      readCanvasText: vi.fn(async () => ({ path: 'README.md', text: '# Sign-in\n', bytes: 10 })),
    })
    let release: () => void = () => {}
    vi.mocked(client.switchAgent).mockImplementationOnce(() => new Promise<string>((resolve) => (release = () => resolve('s2'))))
    withServices(
      <ArtifactRoom
        projectId={PROJECT}
        coordinatorThreadId="thc"
        open={{ id: CANVAS, version: null }}
        canvases={[artifact]}
        drawing={[]}
        lead={null}
        onOpen={vi.fn()}
        onBack={vi.fn()}
      />,
      client,
    )
    const chat = within(await screen.findByRole('region', { name: 'Its chat' }))
    await chat.findByText('Here it is.')
    const box = chat.getByRole('textbox')
    await userEvent.click(chat.getByRole('button', { name: 'Lead: Claude Opus High' }))
    await userEvent.click(await screen.findByRole('radio', { name: /gpt-5\.2-codex/ }))
    await userEvent.keyboard('{Escape}')
    await userEvent.type(box, 'Over to you{Enter}')
    await waitFor(() => expect(client.switchAgent).toHaveBeenCalledTimes(1))
    // The switch is open: the picker is on the agent taking over, not the one going out, and a pick on it is for it.
    await userEvent.click(await chat.findByRole('button', { name: /^Lead: gpt-5\.2-codex/ }))
    await userEvent.click(await screen.findByRole('radio', { name: 'Extra high' }))
    await userEvent.keyboard('{Escape}')
    expect(await chat.findByRole('button', { name: 'Lead: gpt-5.2-codex Extra high' })).toBeTruthy()
    // Said again meanwhile, it is not another switch.
    await userEvent.type(box, 'And this{Enter}')
    expect(client.switchAgent).toHaveBeenCalledTimes(1)
    expect(client.setEffort).not.toHaveBeenCalled()
    landed = true
    release()
    await waitFor(() => expect(client.setEffort).toHaveBeenCalledWith({ threadId: 'th1', agentId: 'codex', effort: 'extra-high' }))
    expect(client.switchAgent).toHaveBeenCalledTimes(1)
  })
})
