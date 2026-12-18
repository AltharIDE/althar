import { QueryObserver } from '@tanstack/react-query'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { ProjectList, ThreadSnapshot, WatchEvent } from '@althar/contracts'

import { follow, GATHER, SAID_KEPT } from '../../../src/renderer/data/feed'
import { tabOf } from '../../../src/renderer/features/tabs/tabs'
import { continued, held, homeSince, keys, makeQueryClient, readFirst, reads, recheckStatus } from '../../../src/renderer/data/reads'
import type { Synced } from '../../../src/renderer/data/synced'
import {
  automationView,
  changed,
  coordinatorSnapshot,
  fakeClient,
  items,
  planUsage,
  project,
  snapshot,
  status,
  streamed,
  usageAccount,
} from '../../fixtures'
import { ofTheLogs } from '../../storeWorkspace'

/*
 * The window's cache beside its store: what a change the store hears ends, read again gathered or only marked, a read
 * under way when a change came read once more, what happens now as it comes, and the screens hearing every change from
 * when they listen.
 */

beforeEach(() => void vi.useFakeTimers({ shouldAdvanceTime: true }))
afterEach(() => void vi.useRealTimers())

const settle = () => vi.advanceTimersByTimeAsync(GATHER + 10)

/** The workspace's id, which names its own log. */
const HOME = `home_${'1'.repeat(32)}`

/** A log the workspace can't go on with from where the window stood in it, to be read again from its ninth change. */
const restart = (log: string): WatchEvent => ({
  _tag: 'SnapshotRequired',
  log,
  why: 'too_old',
  position: { log, sequence: 9, checkpoint: '9'.repeat(32) },
})

/** The store as the feed hears it: the changes of the logs a test emits, and the workspace refusing its watch whole. */
const storeHearing = () => {
  const heard = new Set<(event: WatchEvent) => void>()
  const refusals = new Set<() => void>()
  const synced: Pick<Synced, 'heard' | 'refused'> = {
    heard: (listener) => {
      heard.add(listener)
      return () => void heard.delete(listener)
    },
    refused: (listener) => {
      refusals.add(listener)
      return () => void refusals.delete(listener)
    },
  }
  return { synced, heard, refuse: () => refusals.forEach((listener) => listener()) }
}

const opened = (fake = fakeClient()) => {
  const cache = makeQueryClient()
  const store = storeHearing()
  const feed = follow(fake.client, cache, store.synced)
  const read = reads(fake.client)
  // A change of the logs as the store hears it; what happens now, as the client's own watch of it does.
  const emit = (event: WatchEvent) => (ofTheLogs(event) ? store.heard.forEach((listener) => listener(event)) : fake.emit(event))
  return { ...fake, cache, feed, read, emit, refuse: store.refuse, hearing: store.heard }
}

/** A promise settled from outside, for a read still on its way. */
const later = <A>() => {
  let settleWith: (value: A) => void = () => undefined
  const promise = new Promise<A>((resolve) => (settleWith = resolve))
  return { promise, resolve: (value: A) => settleWith(value) }
}

describe('the window’s watch', () => {
  it('hears the logs as the store does, and what happens now, and passes every change to whoever listens, from then on', () => {
    const { feed, emit, watching, hearing } = opened()
    expect([watching.length, hearing.size]).toEqual([1, 1])
    const heard: Array<string> = []
    emit(changed('task', 't0'))
    const stop = feed.listen((event) =>
      heard.push(event._tag === 'Changed' ? event.aggregateId : event._tag === 'Streaming' ? event.itemId : event._tag),
    )
    emit(changed('task', 't1'))
    emit(streamed('i1', 'Hi'))
    stop()
    emit(changed('task', 't2'))
    expect(heard).toEqual(['t1', 'i1'])
  })

  it('puts plan usage in the cache as it comes, whole, and tells whoever listens', async () => {
    const { client, cache, feed, emit } = opened()
    const heard: Array<string> = []
    feed.listen((event) => heard.push(event._tag))
    const usage = planUsage([usageAccount({ accountName: 'side' })])
    emit({ _tag: 'PlanUsage', usage })
    expect(cache.getQueryData(keys.planUsage)).toEqual(usage)
    emit({ _tag: 'PlanUsage', usage: planUsage() })
    expect(cache.getQueryData(keys.planUsage)).toEqual(planUsage())
    expect(heard).toEqual(['PlanUsage', 'PlanUsage'])
    // Nothing is read: what it carries is all there is.
    expect(client.getPlanUsage).not.toHaveBeenCalled()
  })

  it('reads plan usage again when the watch starts listening again, not the first time', async () => {
    const { client, cache, rewatch, read } = opened()
    await cache.fetchQuery(read.planUsage())
    expect(client.getPlanUsage).toHaveBeenCalledTimes(1)
    rewatch()
    await vi.advanceTimersByTimeAsync(0)
    expect(client.getPlanUsage).toHaveBeenCalledTimes(1)
    // Off screen it is only marked, for its next visit.
    expect(cache.getQueryState(keys.planUsage)?.isInvalidated).toBe(true)
  })

  it('refreshes visible task folders when a project run ends', async () => {
    const { client, cache, emit, read } = opened()
    await cache.fetchQuery(read.folders())
    const stop = new QueryObserver(cache, read.folders()).subscribe(() => undefined)
    emit({ _tag: 'Launches', projectId: 'p1', launches: [] })
    await settle()
    expect(client.getTaskFolders).toHaveBeenCalledTimes(2)
    stop()
  })

  // Off screen, these used to be read again too, on every card an agent's edit moved: every board the window ever opened,
  // on the runtime's one thread. They are marked instead, and read as the person goes back (the test below this one).
  it('reads again what a change ends while it shows, gathered; marks what doesn’t, for its next visit; and nothing else', async () => {
    const { client, cache, emit, read } = opened()
    await Promise.all([cache.fetchQuery(read.projects()), cache.fetchQuery(read.home()), cache.fetchQuery(read.connections())])
    const showing = [
      new QueryObserver(cache, read.projects()).subscribe(() => undefined),
      new QueryObserver(cache, read.home()).subscribe(() => undefined),
    ]
    // A burst of changes to tasks in p1, two of whose cards came out different, reads each once. Their boards are the store's.
    emit(changed('task', 't1', 'th1', 'p1'))
    emit(changed('run', 'r1', 'th1', 'p1'))
    emit(changed('card', 't1', 'th1', 'p1'))
    emit(changed('card', 't2', 'th2', 'p1'))
    await settle()
    expect(client.listProjects).toHaveBeenCalledTimes(2)
    expect(client.getHome).toHaveBeenCalledTimes(2)
    expect(client.getBoard).not.toHaveBeenCalled()
    expect(client.listConnections).toHaveBeenCalledTimes(1)

    // A change of a task that left its card as it was reads nothing of Home, whatever it is of: the runtime says which moved one.
    for (const type of ['thread_item', 'node_attempt', 'external_link', 'conflict_resolution', 'finding'])
      emit(changed(type, `${type}1`, 'th1', 'p1'))
    await settle()
    expect(client.getHome).toHaveBeenCalledTimes(2)

    // A connection reads the connections again, which show in other windows too, on screen or not.
    emit(changed('connection', 'c1', null, null))
    await settle()
    expect(client.listConnections).toHaveBeenCalledTimes(2)

    // Off screen, the same burst only marks them, for their next visit.
    for (const stop of showing) stop()
    const listed = vi.mocked(client.listProjects).mock.calls.length
    emit(changed('card', 't1', 'th1', 'p1'))
    emit(changed('card', 't2', 'th2', 'p2'))
    await settle()
    expect(client.listProjects).toHaveBeenCalledTimes(listed)
    expect(client.getHome).toHaveBeenCalledTimes(2)
    for (const key of [keys.projects, keys.home]) expect(cache.getQueryState(key)?.isInvalidated).toBe(true)
  })

  it('turns a shown project’s ring as its chat’s turn starts, and stops it as the turn ends, with nothing opened again', async () => {
    const { client, cache, emit, read } = opened()
    // The runtime counts the project working only while an agent is at a turn.
    let working = 0
    vi.mocked(client.listProjects).mockImplementation(async () => ({ cursor: 3, projects: [{ ...project, working }] }))
    const tab = new QueryObserver(cache, read.projects())
    const ring = () => {
      const listed = tab.getCurrentResult().data?.projects[0]
      return listed === undefined ? undefined : tabOf(listed, 0).running
    }
    const stop = tab.subscribe(() => undefined)
    await settle()
    // An idle chat, its lead waiting for the person: still.
    expect(ring()).toBe(false)
    // Spoken to: its turn is delivered, and the ring turns.
    working = 1
    emit(changed('turn_delivery', 'd1', 'th1', 'p1'))
    await settle()
    expect(ring()).toBe(true)
    // Its reply over: still again.
    working = 0
    emit(changed('turn_delivery', 'd1', 'th1', 'p1'))
    await settle()
    expect(ring()).toBe(false)
    expect(client.listProjects).toHaveBeenCalledTimes(3)
    stop()
  })

  it('never makes a place the person has been wait: what it read shows at once as they go back, and is read again behind it', async () => {
    const { client, cache, emit, read } = opened()
    const was = await cache.fetchQuery(read.rules('p1'))
    emit(changed('policy', 'pol1', null, 'p1'))
    await settle()
    expect(client.getProjectRules).toHaveBeenCalledTimes(1)
    const again = later<typeof was>()
    vi.mocked(client.getProjectRules).mockImplementationOnce(() => again.promise)
    // Going back: the rules as they were read, at once, while the runtime reads them again.
    expect(await held(cache, read.rules('p1'))).toEqual(was)
    expect(client.getProjectRules).toHaveBeenCalledTimes(2)
    again.resolve({ ...was, revision: 42 })
    await vi.waitFor(() => expect(cache.getQueryData(keys.rules('p1'))).toEqual({ ...was, revision: 42 }))
    expect(cache.getQueryState(keys.rules('p1'))?.isInvalidated).toBe(false)
  })

  it('reads again at once what shows, and behind, where a press goes past, only what reads off screen too', async () => {
    const lanes: Array<readonly [string, boolean]> = []
    let behind = false
    const fake = fakeClient({
      behind: (start) => {
        behind = true
        try {
          return start()
        } finally {
          behind = false
        }
      },
    })
    const { cache, emit, read } = opened(fake)
    const lane = (name: string) => () => void lanes.push([name, behind])
    const listed = await fake.client.listProjects()
    vi.mocked(fake.client.listProjects).mockImplementation(async () => {
      lane('projects')()
      return listed
    })
    vi.mocked(fake.client.getThread).mockImplementation(async () => {
      lane('thread')()
      return snapshot()
    })
    const connections = await fake.client.listConnections()
    vi.mocked(fake.client.listConnections).mockImplementation(async () => {
      lane('connections')()
      return connections
    })
    // As a screen first reads them: not behind. The connections are held, but no screen shows them.
    await cache.fetchQuery(read.projects())
    await cache.fetchQuery(read.thread('th1'))
    await cache.fetchQuery(read.connections())
    const showing = [
      new QueryObserver(cache, read.projects()).subscribe(() => undefined),
      new QueryObserver(cache, read.thread('th1')).subscribe(() => undefined),
    ]
    // As the feed reads them again: a project renamed.
    emit(changed('project', 'p1', null, 'p1'))
    await settle()
    // What shows is read at once: the projects, and the thread, which says its project's name. The connections, which the
    // project's change moves and no screen shows, behind.
    expect(lanes.filter(([name]) => name !== 'connections')).toEqual([
      ['projects', false],
      ['thread', false],
      ['thread', false],
      ['projects', false],
    ])
    expect(lanes.filter(([name]) => name === 'connections')).toEqual([
      ['connections', false],
      ['connections', true],
    ])
    for (const stop of showing) stop()
  })

  it('reads the connections again when a project changes, which says where its code is', async () => {
    const { client, cache, emit, read } = opened()
    await cache.fetchQuery(read.connections())
    // Repositories added or left out, a rename, a removal: each is a project's change.
    emit(changed('project', 'p1', null, 'p1'))
    await settle()
    expect(client.listConnections).toHaveBeenCalledTimes(2)
  })

  it('reads the projects and the home again as a project is archived, which comes on its own log alone', async () => {
    const { client, cache, emit, read } = opened()
    const showing = [new QueryObserver(cache, read.projects()), new QueryObserver(cache, read.home())].map((shown) =>
      shown.subscribe(() => undefined),
    )
    await settle()
    const calls = () => [vi.mocked(client.listProjects).mock.calls.length, vi.mocked(client.getHome).mock.calls.length]
    const before = calls()
    // The project's change, on the project's log: the workspace's holds none of a project's.
    emit(changed('project', 'p1', null, 'p1'))
    await settle()
    expect(calls()).toEqual(before.map((count) => count + 1))
    for (const stop of showing) stop()
  })

  it('reads the home again only while it shows, for a permission the rules answered too; off screen, on its next visit', async () => {
    const { client, cache, emit, read } = opened()
    await cache.fetchQuery(read.home())
    emit(changed('decision', 'd1', 'th1', 'p1'))
    await settle()
    expect(client.getHome).toHaveBeenCalledTimes(1)
    expect(cache.getQueryState(keys.home)?.isInvalidated).toBe(true)
    // Gathered with a change that moves more of it, it is still only marked off screen.
    emit(changed('decision', 'd2', 'th1', 'p1'))
    emit(changed('card', 't1', 'th1', 'p1'))
    await settle()
    expect(client.getHome).toHaveBeenCalledTimes(1)
    // Shown, it reads what it was marked for, and after that each change at once.
    const showing = new QueryObserver(cache, read.home())
    const stop = showing.subscribe(() => undefined)
    await vi.waitFor(() => expect(client.getHome).toHaveBeenCalledTimes(2))
    emit(changed('decision', 'd3', 'th1', 'p1'))
    await settle()
    expect(client.getHome).toHaveBeenCalledTimes(3)
    stop()
  })

  it('marks a thread out of date for its next visit, without reading it now', async () => {
    const { client, cache, emit, read } = opened()
    await cache.fetchQuery(read.thread('th1'))
    await cache.fetchQuery(read.thread('th2'))
    emit(changed('thread_item', 'i1', 'th1'))
    await settle()
    expect(cache.getQueryState(keys.thread('th1'))?.isInvalidated).toBe(true)
    expect(cache.getQueryState(keys.thread('th2'))?.isInvalidated).toBe(false)
    expect(client.getThread).toHaveBeenCalledTimes(2)
    // The next visit reads it, and it is current again.
    await cache.fetchQuery(read.thread('th1'))
    expect(client.getThread).toHaveBeenCalledTimes(3)
    expect(cache.getQueryState(keys.thread('th1'))?.isInvalidated).toBe(false)
  })

  it('marks a coordinator by its own thread, its project’s cards, and any connection', async () => {
    const { cache, emit, read } = opened()
    await cache.fetchQuery(read.coordinator('p1'))
    const state = () => cache.getQueryState(keys.coordinator('p1'))
    const marks = (event: ReturnType<typeof changed>) => {
      cache.setQueryData(keys.coordinator('p1'), cache.getQueryData(keys.coordinator('p1')))
      expect(state()?.isInvalidated).toBe(false)
      emit(event)
      return state()?.isInvalidated
    }
    expect(marks(changed('thread_item', 'i1', coordinatorSnapshot().threadId))).toBe(true)
    expect(marks(changed('run', 'r1', 'th9', 'p1'))).toBe(true)
    expect(marks(changed('connection', 'c1', null, null))).toBe(true)
    expect(marks(changed('run', 'r1', 'th9', 'p2'))).toBe(false)
    expect(marks(changed('thread_item', 'i1', 'th9', 'p1'))).toBe(false)
  })

  it('reads a project’s repositories again only while they show, as a connection changes too, and marks its threads when it is renamed', async () => {
    const { client, cache, emit, read } = opened()
    // A task on screen reads its project's new name at once.
    const onScreen = new QueryObserver(cache, read.thread('th1'))
    const watching = onScreen.subscribe(() => undefined)
    await vi.waitFor(() => expect(cache.getQueryData(keys.thread('th1'))).toBeDefined())
    emit(changed('project', 'p1', null, 'p1'))
    await vi.waitFor(() => expect(client.getThread).toHaveBeenCalledTimes(2))
    watching()
    await cache.fetchQuery(read.repositories('p1'))
    await cache.fetchQuery(read.thread('th1'))
    await cache.fetchQuery(read.coordinator('p1'))
    const showing = new QueryObserver(cache, read.repositories('p1'))
    const stop = showing.subscribe(() => undefined)
    emit(changed('project', 'p1', null, 'p1'))
    await settle()
    expect(client.getRepositories).toHaveBeenCalledTimes(2)
    // The thread and the coordinator say the project's name: read again on their next visit.
    expect(cache.getQueryState(keys.thread('th1'))?.isInvalidated).toBe(true)
    expect(cache.getQueryState(keys.coordinator('p1'))?.isInvalidated).toBe(true)
    // Another project's change touches neither.
    cache.setQueryData(keys.thread('th1'), cache.getQueryData(keys.thread('th1')))
    emit(changed('project', 'p2', null, 'p2'))
    await settle()
    expect(cache.getQueryState(keys.thread('th1'))?.isInvalidated).toBe(false)
    expect(client.getRepositories).toHaveBeenCalledTimes(2)
    // A code host connected, which no project names, says where any project's work goes.
    emit(changed('connection', 'c1', null, null))
    await settle()
    expect(client.getRepositories).toHaveBeenCalledTimes(3)
    stop()
    // Off screen, a task made in it marks them for the next visit.
    emit(changed('task', 't1', 'th1', 'p1'))
    await settle()
    expect(client.getRepositories).toHaveBeenCalledTimes(3)
    expect(cache.getQueryState(keys.repositories('p1'))?.isInvalidated).toBe(true)
  })

  it('reads the skills again when one changes, on screen or not, so another window shows it too', async () => {
    const { client, cache, emit, read } = opened()
    await cache.fetchQuery(read.skills())
    emit(changed('skill', 'brainstorming', null, null))
    await settle()
    expect(client.listSkills).toHaveBeenCalledTimes(2)
    // Nothing else reads them again.
    emit(changed('task', 't1', 'th1', 'p1'))
    await settle()
    expect(client.listSkills).toHaveBeenCalledTimes(2)
  })

  it('reads a project’s rules again when they change, as an answer kept as a rule changes them, only while they show', async () => {
    const { client, cache, emit, read } = opened()
    await cache.fetchQuery(read.rules('p1'))
    const showing = new QueryObserver(cache, read.rules('p1'))
    const stop = showing.subscribe(() => undefined)
    emit(changed('policy', 'pol1', null, 'p1'))
    await settle()
    expect(client.getProjectRules).toHaveBeenCalledTimes(2)
    stop()
    emit(changed('policy', 'pol2', null, 'p1'))
    await settle()
    expect(client.getProjectRules).toHaveBeenCalledTimes(2)
    expect(cache.getQueryState(keys.rules('p1'))?.isInvalidated).toBe(true)
  })

  it('reads a project’s automations again as one changes or runs, and the page of the one it is, only while they show', async () => {
    const { client, cache, emit, read } = opened()
    vi.mocked(client.getAutomation).mockImplementation(async ({ automationId }) => ({
      cursor: 6,
      automation: automationView({ id: automationId, projectId: automationId === 'auto9' ? 'p2' : 'p1' }),
    }))
    await cache.fetchQuery(read.automations('p1'))
    await cache.fetchQuery(read.automation('auto1'))
    await cache.fetchQuery(read.automation('auto2'))
    await cache.fetchQuery(read.automation('auto9'))
    await cache.fetchQuery(read.coordinator('p1'))
    const showing = [
      new QueryObserver(cache, read.automations('p1')),
      new QueryObserver(cache, read.automation('auto1')),
      new QueryObserver(cache, read.automation('auto2')),
      new QueryObserver(cache, read.automation('auto9')),
    ].map((observer) => observer.subscribe(() => undefined))
    const pages = () => vi.mocked(client.getAutomation).mock.calls.map(([{ automationId }]) => automationId)
    // One changed: the tab, and its own page.
    emit(changed('automation', 'auto1', null, 'p1'))
    await settle()
    expect(client.getAutomations).toHaveBeenCalledTimes(2)
    expect(pages()).toEqual(['auto1', 'auto2', 'auto9', 'auto1'])
    // The coordinator's cards of it say where it stands.
    expect(cache.getQueryState(keys.coordinator('p1'))?.isInvalidated).toBe(true)
    // One ran: the tab, and every page of the project's, as a run is said by its occurrence.
    emit(changed('automation_occurrence', 'occ1', null, 'p1'))
    await settle()
    expect(client.getAutomations).toHaveBeenCalledTimes(3)
    expect(pages().slice(4).toSorted()).toEqual(['auto1', 'auto2'])
    // A task's call opened or answered changes whether its automation needs the person.
    emit(changed('attention_request', 'attn1', 't1', 'p1'))
    await settle()
    expect(client.getAutomations).toHaveBeenCalledTimes(4)
    expect(pages().slice(6).toSorted()).toEqual(['auto1', 'auto2'])
    for (const stop of showing) stop()
    // Off screen, only marked for the next visit.
    emit(changed('automation', 'auto1', null, 'p1'))
    await settle()
    expect(client.getAutomations).toHaveBeenCalledTimes(4)
    expect(cache.getQueryState(keys.automations('p1'))?.isInvalidated).toBe(true)
    expect(cache.getQueryState(keys.automation('auto1'))?.isInvalidated).toBe(true)
  })

  it('marks a project’s threads when its rules change, by whose switch its tasks allow everything', async () => {
    const { client, cache, emit, read } = opened()
    await cache.fetchQuery(read.thread('th1'))
    emit(changed('policy', 'pol1', null, 'p1'))
    await settle()
    // Its threads are read on their next visit; a task on screen reads its own head.
    expect(cache.getQueryState(keys.thread('th1'))?.isInvalidated).toBe(true)
    expect(client.getThread).toHaveBeenCalledTimes(1)
    // Another project's rules touch neither.
    cache.setQueryData(keys.thread('th1'), cache.getQueryData(keys.thread('th1')))
    emit(changed('policy', 'pol2', null, 'p2'))
    await settle()
    expect(cache.getQueryState(keys.thread('th1'))?.isInvalidated).toBe(false)
  })

  it('reads again only what a log the workspace can’t go on with moves, a project’s or the workspace’s own, the rest as they were', async () => {
    const { client, cache, emit, read } = opened()
    await Promise.all([
      cache.fetchQuery(read.projects()),
      cache.fetchQuery(read.home()),
      cache.fetchQuery(read.rules('p1')),
      cache.fetchQuery(read.rules('p2')),
      cache.fetchQuery(read.connections()),
      cache.fetchQuery(read.thread('th1')),
      cache.fetchQuery(read.coordinator('p1')),
    ])
    const showing = [
      new QueryObserver(cache, read.projects()),
      new QueryObserver(cache, read.home()),
      new QueryObserver(cache, read.rules('p1')),
      new QueryObserver(cache, read.rules('p2')),
      new QueryObserver(cache, read.connections()),
      new QueryObserver(cache, read.thread('th1')),
    ].map((shown) => shown.subscribe(() => undefined))
    const rules = (projectId: string) => vi.mocked(client.getProjectRules).mock.calls.filter(([asked]) => asked.projectId === projectId)
    // p1's: its rules, its thread whole, its coordinator for its next visit, and the projects and the home, which show its
    // cards; not p2's rules, nor the connections. Its board is the store's, which reads it again itself.
    emit(restart('p1'))
    await settle()
    expect([rules('p1').length, rules('p2').length]).toEqual([2, 1])
    expect(client.getThread).toHaveBeenCalledTimes(2)
    expect(cache.getQueryState(keys.coordinator('p1'))?.isInvalidated).toBe(true)
    expect([vi.mocked(client.listProjects).mock.calls.length, vi.mocked(client.getHome).mock.calls.length]).toEqual([2, 2])
    expect(client.listConnections).toHaveBeenCalledTimes(1)
    // The workspace's own: the projects, the home and the connections, and no project's rules or thread.
    emit(restart(HOME))
    await settle()
    expect([vi.mocked(client.listProjects).mock.calls.length, vi.mocked(client.getHome).mock.calls.length]).toEqual([3, 3])
    expect(client.listConnections).toHaveBeenCalledTimes(2)
    expect(client.getProjectRules).toHaveBeenCalledTimes(3)
    expect(client.getThread).toHaveBeenCalledTimes(2)
    for (const stop of showing) stop()
  })

  it('reads once more what was being read when a change touched it, while it shows; marks it, where it doesn’t', async () => {
    const { client, cache, emit, read } = opened()
    const first = later<ProjectList>()
    vi.mocked(client.listProjects).mockImplementationOnce(() => first.promise)
    const showing = new QueryObserver(cache, read.projects())
    const stop = showing.subscribe(() => undefined)
    await vi.waitFor(() => expect(client.listProjects).toHaveBeenCalledTimes(1))
    emit(changed('project', 'p1', null, 'p1'))
    first.resolve({ cursor: 3, projects: [project] })
    await vi.waitFor(() => expect(cache.getQueryData(keys.projects)).toBeDefined())
    await settle()
    // The first read, and one more for the change it may have missed; not a third when the gathered changes are read.
    expect(client.listProjects).toHaveBeenCalledTimes(2)

    // A read begun after a change holds it: nothing more.
    emit(changed('project', 'p1', null, 'p1'))
    await settle()
    expect(client.listProjects).toHaveBeenCalledTimes(3)
    stop()

    // Off screen, a read under way as a change touched it is marked as it lands, for the next visit.
    const second = later<ProjectList>()
    vi.mocked(client.listProjects).mockImplementationOnce(() => second.promise)
    const reading = cache.fetchQuery({ ...read.projects(), staleTime: 0 })
    emit(changed('project', 'p1', null, 'p1'))
    second.resolve({ cursor: 4, projects: [project] })
    await reading
    await settle()
    expect(client.listProjects).toHaveBeenCalledTimes(4)
    expect(cache.getQueryState(keys.projects)?.isInvalidated).toBe(true)
  })

  it('lets a read under way land while what it shows keeps changing, then reads it once more', async () => {
    const { client, cache, emit, read } = opened()
    const was = await cache.fetchQuery(read.projects())
    const stop = new QueryObserver(cache, read.projects()).subscribe(() => undefined)
    const slow = later<typeof was>()
    vi.mocked(client.listProjects).mockImplementationOnce(() => slow.promise)
    const landed: Array<number> = []
    cache.getQueryCache().subscribe((event) => {
      if (event.type === 'updated' && event.action.type === 'success') landed.push((event.query.state.data as typeof was).cursor)
    })
    // Its cards change, and keep changing a moment apart, longer than the board takes to read.
    for (const n of [1, 2, 3, 4, 5]) {
      emit(changed('card', `t${n}`, `th${n}`, 'p1'))
      await settle()
    }
    // The read under way is let finish: what it read shows, rather than each gathered change cutting it short.
    slow.resolve({ ...was, cursor: 99 })
    await settle()
    await settle()
    // One read under way, and one more as it ends, for what changed while it ran.
    expect(landed).toEqual([99, was.cursor])
    expect(client.listProjects).toHaveBeenCalledTimes(3)
    stop()
  })

  it('forgets a read the cache lets go, so reads keyed anew each time don’t pile up', async () => {
    const { cache, emit, feed, read } = opened()
    for (const id of ['p1', 'p2', 'p3']) await cache.fetchQuery(read.rules(id))
    for (const id of ['p1', 'p2', 'p3']) emit(changed('policy', 'pol1', null, id))
    await settle()
    const all = feed.remembered()
    expect(all).toBeGreaterThanOrEqual(3)
    for (const id of ['p1', 'p2', 'p3']) cache.removeQueries({ queryKey: read.rules(id).queryKey, exact: true })
    expect(feed.remembered()).toBe(all - 3)
    cache.removeQueries()
    expect(feed.remembered()).toBe(0)
  })

  it('marks a thread again when it was being read as a change touched it', async () => {
    const { client, cache, emit, read } = opened()
    const first = later<ThreadSnapshot>()
    vi.mocked(client.getThread).mockImplementationOnce(() => first.promise)
    const reading = cache.fetchQuery(read.thread('th1'))
    emit(changed('thread_item', 'i1', 'th1'))
    first.resolve(snapshot())
    await reading
    expect(cache.getQueryState(keys.thread('th1'))?.isInvalidated).toBe(true)
  })

  it('says what a screen that stopped listening missed: anything on its thread, and what its threads hold of its project', () => {
    const { feed, emit } = opened()
    const of = { threadId: 'th1', projectId: 'p1' }
    const hid = feed.now()
    // Another task's thread at work, in the same project and in another, and its project's terminals: nothing of it.
    emit(changed('thread_item', 'i1', 'th2'))
    emit(changed('card', 't2', 'th2'))
    emit(changed('task', 't3', 'th3', 'p2'))
    emit(streamed('i1', 'Hi', 'th2'))
    emit({ _tag: 'Terminals', projectId: 'p1', terminals: [] })
    emit({ _tag: 'PlanUsage', usage: planUsage() })
    expect(feed.missed(hid, of)).toBe(false)
    const said: ReadonlyArray<WatchEvent> = [
      changed('thread_item', 'i2'),
      changed('card', 't1'),
      { _tag: 'Context', threadId: 'th1', used: 10, size: 100 },
      { _tag: 'Background', threadId: 'th1', background: [] },
      streamed('i2', 'Hi'),
      { _tag: 'Launches', projectId: 'p1', launches: [] },
      changed('policy', 'p1', null),
      changed('project', 'p1', null),
    ]
    for (const event of said) {
      const before = feed.now()
      emit(event)
      expect(feed.missed(before, of)).toBe(true)
      // Only what came after it asks from.
      expect(feed.missed(feed.now(), of)).toBe(false)
    }
    // Another project's rules are not its own.
    const before = feed.now()
    emit(changed('policy', 'p2', null, 'p2'))
    expect(feed.missed(before, of)).toBe(false)
  })

  it('says a screen missed anything once the watch broke, the workspace refused it whole or its project’s log was read again', () => {
    const { feed, rewatch, emit, refuse } = opened()
    const of = { threadId: 'th1', projectId: 'p1' }
    const hid = feed.now()
    rewatch()
    expect(feed.missed(hid, of)).toBe(true)
    expect(feed.missed(feed.now(), of)).toBe(false)
    // Another project's log, or the workspace's own, read again is not its own.
    const shown = feed.now()
    emit(restart('p2'))
    emit(restart(HOME))
    expect(feed.missed(shown, of)).toBe(false)
    emit(restart('p1'))
    expect(feed.missed(shown, of)).toBe(true)
    const before = feed.now()
    refuse()
    expect(feed.missed(before, of)).toBe(true)
  })

  it('starts again past the threads it remembers the last word of, saying each screen missed something', () => {
    const { feed, emit } = opened()
    const of = { threadId: 'th1', projectId: 'p1' }
    const hid = feed.now()
    for (let i = 0; i <= SAID_KEPT; i++) emit(changed('thread_item', `i${i}`, `other${i}`))
    expect(feed.missed(hid, of)).toBe(true)
  })

  it('tells whoever asks each time the watch listens again', () => {
    const { feed, rewatch } = opened()
    const again = vi.fn()
    const unlisten = feed.rewatched(again)
    rewatch()
    expect(again).toHaveBeenCalledOnce()
    unlisten()
    rewatch()
    expect(again).toHaveBeenCalledOnce()
    feed.rewatched(again)
    feed.stop()
    rewatch()
    expect(again).toHaveBeenCalledOnce()
  })

  it('stops hearing either when told to', () => {
    const { feed, listeners, hearing } = opened()
    expect([listeners.size, hearing.size]).toEqual([1, 1])
    feed.stop()
    expect([listeners.size, hearing.size]).toEqual([0, 0])
  })

  it('reads everything again, and says each screen missed something, as the workspace refuses the watch whole', async () => {
    const { client, cache, feed, read, refuse } = opened()
    await cache.fetchQuery(read.projects())
    const again = vi.fn()
    feed.rewatched(again)
    refuse()
    await vi.waitFor(() => expect(cache.getQueryData(keys.projects)).toBeUndefined())
    expect(again).toHaveBeenCalledOnce()
    await cache.fetchQuery(read.projects())
    expect(client.listProjects).toHaveBeenCalledTimes(2)
  })
})

describe('the window’s reads', () => {
  const page = (sequences: ReadonlyArray<number>, earlier: boolean) =>
    snapshot({ items: sequences.map((sequence) => ({ ...items.says(`#${sequence}`), id: `i${sequence}`, sequence })), earlier })
  const sequences = (thread: ThreadSnapshot) => thread.items.map((item) => item.sequence)

  it('keeps what the window holds of a thread’s items across a read of its head, until its conversation is rewritten', () => {
    const was = { ...page([1, 2, 3], true), conversationVersion: 1 }
    // The items are the store's, which the screen keeps current: a read of the thread takes its head alone.
    const read = continued(was, { ...page([3, 4], false), task: { ...was.task, title: 'Renamed' } })
    expect([sequences(read), read.earlier, read.task.title]).toEqual([[1, 2, 3], true, 'Renamed'])
    expect(sequences(continued(undefined, page([9], false)))).toEqual([9])
    // Undone, the conversation is another: the read's own, until the store has the new one.
    const undone = { ...page([1, 2], false), conversationVersion: 2 }
    expect(sequences(continued(was, undone))).toEqual([1, 2])
  })

  it('reads the workspace from where it was pinned, for each window', async () => {
    const { client, cache, read } = opened()
    await cache.fetchQuery(read.home())
    expect(client.getHome).toHaveBeenLastCalledWith({ cached: true })
    homeSince(client).since = '2026-10-07T09:00:00.000Z'
    await cache.fetchQuery({ ...read.home(), staleTime: 0 })
    expect(client.getHome).toHaveBeenLastCalledWith({ since: '2026-10-07T09:00:00.000Z', cached: true })
    expect(homeSince(fakeClient().client).since).toBeUndefined()
  })

  it('asks every agent again and keeps what they say; waits for a screen’s reads, failed or not', async () => {
    const { client, cache } = opened()
    await recheckStatus(client, cache)
    expect(client.status).toHaveBeenCalledWith({ recheck: true })
    expect(cache.getQueryData(keys.status)).toEqual(status)
    await expect(readFirst(Promise.resolve(1), Promise.reject(new Error('no')))).resolves.toBeUndefined()
  })
})
