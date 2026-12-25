import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useEffect, useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type BoardSnapshot, type BoardTask, type Machine, type ProjectSummary } from '@althar/contracts'

import type { Client } from '../../../../src/renderer/data/client'
import { HomeView } from '../../../../src/renderer/features/home/HomeView'
import { useHome } from '../../../../src/renderer/features/home/useHome'
import { useStart } from '../../../../src/renderer/features/start/useStart'
import { useCoordinatorShown, useCoordinatorWanted } from '../../../../src/renderer/shared/composer/openCoordinator'
import { card, fakeClient, home, items, project, snapshot } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * The person's chats on this computer, at the home's side: those pinned
 * first, in the order pinned, then the latest; those archived folded apart.
 * Pin and Archive show at once and come back, with why, where the runtime
 * refuses. A chat opens in the middle, under its bar: the way back, which
 * Escape takes too, its title, which renames it, Pin, and its options:
 * Rename, Make it a task in a project, which hands it to that project's
 * coordinator, and Archive.
 */

const HERE = 'proj_here'
const halyard: ProjectSummary = { ...project, id: 'p2', name: 'halyard', slug: 'halyard', ink: 'rose' }
const machine: Machine = {
  system: 'macOS 26.1',
  cores: 8,
  memory: 32 * 1024 ** 3,
  disk: null,
  git: '2.43.0',
  chats: { projectId: HERE, computer: 'This Mac' },
}

const chat = (one: Partial<BoardTask> & Pick<BoardTask, 'taskId' | 'title'>): BoardTask =>
  ({
    ...card(),
    state: 'open',
    createdAt: '2026-12-01T09:00:00.000Z',
    settledAt: null,
    changed: null,
    here: [],
    scratch: true,
    phase: 'ready',
    threadId: `th_${one.taskId}`,
    ...one,
  }) as BoardTask

const said = (at: string) => ({ at, by: 'lead' as const, said: 'An answer.' })

const chats: ReadonlyArray<BoardTask> = [
  chat({ taskId: 'c1', title: 'Why is my Mac slow?', latest: said('2026-12-05T10:00:00.000Z') }),
  chat({ taskId: 'c2', title: 'Rename the photos', latest: said('2026-12-01T10:00:00.000Z') }),
  chat({ taskId: 'c3', title: 'What does this error mean?', phase: 'running', latest: said('2026-12-08T10:00:00.000Z') }),
  chat({ taskId: 'c4', title: 'Sort my downloads', phase: 'waiting', latest: said('2026-12-03T10:00:00.000Z') }),
  chat({ taskId: 'c5', title: 'An old question', phase: 'settled', state: 'done', settledAt: '2026-11-20T10:00:00.000Z' }),
  // Opened, and nothing said in it yet: not listed.
  chat({ taskId: 'c6', title: '', phase: 'running', unsaid: true }),
]

const board = (tasks: ReadonlyArray<BoardTask>): BoardSnapshot => ({ cursor: 1, tasks, calls: [], settledTotal: 0 })

/** A client of a home on the person's own computer, with chats in its place, and kestrel and halyard. */
const ours = (overrides: Partial<Client> = {}) =>
  fakeClient({
    getMachine: vi.fn(async () => machine),
    getHome: vi.fn(async () => home({ projects: [project, halyard] })),
    getBoard: vi.fn(async ({ projectId }: { projectId: string }) => board(projectId === HERE ? chats : [])),
    getPins: vi.fn(async () => ['c2']),
    getThread: vi.fn(async ({ threadId }: { threadId: string }) =>
      snapshot({
        threadId,
        project: { id: HERE, name: 'This Mac' },
        task: { ...snapshot().task, id: 'c1', title: 'Why is my Mac slow?', scratch: true, phase: 'ready' },
        items: [items.you('Why is my Mac slow?'), items.says('Spotlight is indexing a large folder.')],
      }),
    ),
    ...overrides,
  })

/** What a project's view hears said to its coordinator from elsewhere, and whether the coordinator took it. */
function Coordinator({
  projectId,
  onWords,
  takes = true,
}: {
  projectId: string
  onWords: (words: string | null) => void
  takes?: boolean
}) {
  useCoordinatorWanted(projectId, (words) => {
    onWords(words)
    return Promise.resolve(takes)
  })
  return null
}

/** A project's screen shown, its conversation not read yet. */
function Shown({ projectId }: { projectId: string }) {
  useCoordinatorShown(projectId, false)
  return null
}

function Home({ onTalk = vi.fn(), onLeaveChat = vi.fn() }: { onTalk?: (projectId: string) => void; onLeaveChat?: () => void }) {
  const [open, setOpen] = useState<string | undefined>(undefined)
  return (
    <HomeView
      model={useHome()}
      start={useStart()}
      chat={open}
      onOpenChat={setOpen}
      onBack={() => setOpen(undefined)}
      onLeaveChat={() => {
        onLeaveChat()
        setOpen(undefined)
      }}
      onProject={vi.fn()}
      onTalk={onTalk}
      onTask={vi.fn()}
    />
  )
}

const list = () => within(screen.getByRole('region', { name: 'Chats' }))
/** The chats listed, each as it is read out, without when. */
const rows = () =>
  list()
    .getAllByRole('button')
    .flatMap((button) => {
      const label = button.getAttribute('aria-label') ?? ''
      return chats.some((one) => one.title !== '' && label.startsWith(one.title)) ? [label.replace(/, [^,]*\d[^,]*$|, just now$/, '')] : []
    })
const row = (title: string) => {
  const item = list()
    .getAllByRole('button')
    .find((button) => (button.getAttribute('aria-label') ?? '').startsWith(title))
    ?.closest('li')
  if (item == null) throw new Error(`No chat ${title}`)
  return within(item)
}

describe('the chats at the home’s side', () => {
  it('brings what was written in a chat that doesn’t start back to the home’s composer, after the words it began with', async () => {
    let refuse: (failure: unknown) => void = () => undefined
    const startTask = vi.fn(() => new Promise<never>((_, reject) => (refuse = reject)))
    withServices(<Home />, ours({ startTask }).client)
    await screen.findByRole('region', { name: 'Chats' })
    const main = within(screen.getByRole('main'))
    await userEvent.type(await main.findByRole('textbox'), 'Which file is biggest?{Enter}')
    await waitFor(() => expect(startTask).toHaveBeenCalledOnce())
    // Open on its words, its own composer takes the next.
    await userEvent.type(await main.findByRole('textbox'), 'And which is oldest?')
    await act(async () => refuse(new ApiError({ reason: 'conflict', message: 'The agent is signed out.' })))
    await screen.findByText(/The agent is signed out\./)
    expect(main.getByRole('textbox')).toHaveProperty('value', 'Which file is biggest?\n\nAnd which is oldest?')
  })

  it('lists the pinned first, then the latest, says which work or wait on the person, and folds the archived apart', async () => {
    withServices(<Home />, ours().client)
    await screen.findByRole('region', { name: 'Chats' })
    await waitFor(() =>
      expect(rows()).toEqual([
        'Rename the photos, pinned',
        'What does this error mean?, at work',
        'Why is my Mac slow?',
        'Sort my downloads, needs you',
      ]),
    )
    expect(list().getByRole('button', { name: 'Archived 1' })).toBeTruthy()
  })

  it('pins and unpins at once, and takes a pin back, with why, where the runtime refuses it', async () => {
    // The first answered when the test says, refused; the rest kept, as the pins read after say.
    let refuse: (failure: unknown) => void = () => undefined
    let pins: ReadonlyArray<string> = ['c2']
    const pinTask = vi
      .fn()
      .mockImplementationOnce(() => new Promise<void>((_, reject) => (refuse = reject)))
      .mockImplementation(async ({ taskId, pinned }: { taskId: string; pinned: boolean }) => {
        pins = pinned ? [taskId, ...pins.filter((one) => one !== taskId)] : pins.filter((one) => one !== taskId)
      })
    const getPins = vi.fn(async () => pins)
    withServices(<Home />, ours({ pinTask, getPins }).client)
    await waitFor(() => expect(rows()[0]).toBe('Rename the photos, pinned'))

    await userEvent.click(row('Why is my Mac slow?').getByRole('button', { name: 'Pin' }))
    expect(rows().slice(0, 2)).toEqual(['Why is my Mac slow?, pinned', 'Rename the photos, pinned'])
    expect(pinTask).toHaveBeenCalledWith({ taskId: 'c1', pinned: true })
    await act(async () => refuse(new ApiError({ reason: 'Invalid', message: 'The chat is gone.' })))
    expect(await screen.findByText('Couldn’t pin “Why is my Mac slow?”. The chat is gone.')).toBeTruthy()
    expect(rows()[0]).toBe('Rename the photos, pinned')

    // Again, kept: it stays, as the pins read after say.
    await userEvent.click(row('Why is my Mac slow?').getByRole('button', { name: 'Pin' }))
    expect(rows()[0]).toBe('Why is my Mac slow?, pinned')
    await waitFor(() => expect(getPins).toHaveBeenCalledTimes(2))
    expect(rows().slice(0, 2)).toEqual(['Why is my Mac slow?, pinned', 'Rename the photos, pinned'])

    // Unpinned, it goes back among the rest at once.
    await userEvent.click(row('Rename the photos').getByRole('button', { name: 'Unpin' }))
    expect(pinTask).toHaveBeenLastCalledWith({ taskId: 'c2', pinned: false })
    expect(rows().at(-1)).toBe('Rename the photos')
    await waitFor(() => expect(getPins).toHaveBeenCalledTimes(3))
    expect(rows().at(-1)).toBe('Rename the photos')
  })

  it('archives at once, and brings it back, with why, where the runtime refuses it', async () => {
    let refuse: (failure: unknown) => void = () => undefined
    const markTaskDone = vi
      .fn()
      .mockImplementationOnce(() => new Promise<void>((_, reject) => (refuse = reject)))
      .mockResolvedValue(undefined)
    withServices(<Home />, ours({ markTaskDone }).client)
    await waitFor(() => expect(rows()).toContain('Why is my Mac slow?'))

    await userEvent.click(row('Why is my Mac slow?').getByRole('button', { name: 'Archive' }))
    expect(markTaskDone).toHaveBeenCalledWith({ taskId: 'c1' })
    expect(rows()).not.toContain('Why is my Mac slow?')
    expect(list().getByRole('button', { name: 'Archived 2' })).toBeTruthy()
    await act(async () => refuse(new ApiError({ reason: 'Invalid', message: 'It is still at work.' })))
    expect(await screen.findByText('Couldn’t archive “Why is my Mac slow?”. It is still at work.')).toBeTruthy()
    expect(rows()).toContain('Why is my Mac slow?')
    expect(list().getByRole('button', { name: 'Archived 1' })).toBeTruthy()

    await userEvent.click(row('Why is my Mac slow?').getByRole('button', { name: 'Archive' }))
    expect(rows()).not.toContain('Why is my Mac slow?')
    expect(list().getByRole('button', { name: 'Archived 2' })).toBeTruthy()
  })

  it('opens a chat in the middle under its bar: the way back, which Escape takes too, its title, Pin and its options', async () => {
    const pinTask = vi.fn(async () => undefined)
    const getPins = vi.fn(async (): Promise<ReadonlyArray<string>> => (pinTask.mock.calls.length > 0 ? ['c1', 'c2'] : ['c2']))
    withServices(<Home />, ours({ pinTask, getPins }).client)
    await waitFor(() => expect(rows()).toContain('Why is my Mac slow?'))

    await userEvent.click(list().getByRole('button', { name: /^Why is my Mac slow\?/ }))
    const back = await screen.findByRole('button', { name: /^Back to Home/ })
    expect(await screen.findByText('Spotlight is indexing a large folder.')).toBeTruthy()
    expect(
      list()
        .getByRole('button', { name: /^Why is my Mac slow\?/ })
        .getAttribute('aria-current'),
    ).toBe('true')
    // Not the home's ask: the chat's own composer, under its title; what its lead says is signed as itself, not Coordinator.
    const middle = within(screen.getByRole('main'))
    expect(middle.getByRole('heading', { level: 2, name: 'Why is my Mac slow?' })).toBeTruthy()
    expect(middle.queryByRole('article', { name: 'Coordinator' })).toBeNull()
    expect(screen.queryByRole('textbox', { name: /^Ask anything/ })).toBeNull()
    await userEvent.click(middle.getByRole('button', { name: 'Pin' }))
    expect(pinTask).toHaveBeenCalledWith({ taskId: 'c1', pinned: true })
    expect(await middle.findByRole('button', { name: 'Unpin' })).toBeTruthy()
    await userEvent.click(middle.getByRole('button', { name: 'Chat options' }))
    const options = within(await screen.findByRole('menu', { name: 'Chat options' }))
    expect(options.getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['Rename', 'kestrel', 'halyard', 'Archive'])
    // Escape closes them, and leaves the chat open.
    await userEvent.keyboard('{Escape}')
    expect(screen.queryByRole('menu')).toBeNull()
    expect(middle.getByRole('heading', { level: 2, name: 'Why is my Mac slow?' })).toBeTruthy()

    await userEvent.click(back)
    expect(await screen.findByRole('textbox', { name: 'Ask anything' })).toBeTruthy()

    // Escape, from in the chat, goes back too.
    await userEvent.click(list().getByRole('button', { name: /^Why is my Mac slow\?/ }))
    await screen.findByRole('button', { name: /^Back to Home/ })
    await userEvent.click(within(screen.getByRole('main')).getByRole('textbox'))
    await userEvent.keyboard('{Escape}')
    expect(await screen.findByRole('textbox', { name: 'Ask anything' })).toBeTruthy()
  })

  it('renames the chat open from its title, in its row too at once, and takes it back, with why, where the runtime refuses', async () => {
    let refuse: (failure: unknown) => void = () => undefined
    const renameTask = vi
      .fn()
      .mockImplementationOnce(() => new Promise<void>((_, reject) => (refuse = reject)))
      .mockResolvedValue(undefined)
    withServices(<Home />, ours({ renameTask }).client)
    await waitFor(() => expect(rows()).toContain('Why is my Mac slow?'))
    await userEvent.click(list().getByRole('button', { name: /^Why is my Mac slow\?/ }))
    const middle = within(screen.getByRole('main'))

    await userEvent.click(await middle.findByRole('button', { name: 'Rename: Why is my Mac slow?' }))
    const field = middle.getByRole('textbox', { name: 'Rename' })
    await userEvent.clear(field)
    await userEvent.type(field, 'Spotlight indexing{Enter}')
    expect(renameTask).toHaveBeenCalledWith({ taskId: 'c1', title: 'Spotlight indexing' })
    expect(middle.getByRole('heading', { level: 2, name: 'Spotlight indexing' })).toBeTruthy()
    expect(list().getByRole('button', { name: /^Spotlight indexing/ })).toBeTruthy()
    await act(async () => refuse(new ApiError({ reason: 'Invalid', message: 'It went.' })))
    expect(await screen.findByText('Couldn’t rename “Why is my Mac slow?”. It went.')).toBeTruthy()
    expect(middle.getByRole('heading', { level: 2, name: 'Why is my Mac slow?' })).toBeTruthy()
    // What was typed is what the next rename opens on, until one goes through.
    await userEvent.click(middle.getByRole('button', { name: 'Rename: Why is my Mac slow?' }))
    expect(middle.getByRole('textbox', { name: 'Rename' })).toHaveProperty('value', 'Spotlight indexing')
    await userEvent.keyboard('{Enter}')
    expect(renameTask).toHaveBeenCalledTimes(2)
    expect(middle.getByRole('heading', { level: 2, name: 'Spotlight indexing' })).toBeTruthy()
  })

  it('archives the chat open from its options, and goes back home', async () => {
    const { client } = ours()
    withServices(<Home />, client)
    await waitFor(() => expect(rows()).toContain('Why is my Mac slow?'))
    await userEvent.click(list().getByRole('button', { name: /^Why is my Mac slow\?/ }))
    await userEvent.click(await within(screen.getByRole('main')).findByRole('button', { name: 'Chat options' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Archive' }))
    expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: 'c1' })
    expect(await screen.findByRole('textbox', { name: 'Ask anything' })).toBeTruthy()
    expect(rows()).not.toContain('Why is my Mac slow?')
  })

  /** Opens the chat, and makes it a task in halyard from its options. */
  const makeItATask = async () => {
    await waitFor(() => expect(rows()).toContain('Why is my Mac slow?'))
    await userEvent.click(list().getByRole('button', { name: /^Why is my Mac slow\?/ }))
    await userEvent.click(await within(screen.getByRole('main')).findByRole('button', { name: 'Chat options' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'halyard' }))
  }

  it('makes a chat a task: goes to the project at once, hands it to its coordinator with what the person said, then archives it', async () => {
    const onTalk = vi.fn()
    const onLeaveChat = vi.fn()
    const heard = vi.fn()
    const { client } = ours()
    withServices(
      <>
        <Home onTalk={onTalk} onLeaveChat={onLeaveChat} />
        <Coordinator projectId="p2" onWords={heard} />
      </>,
      client,
    )
    await makeItATask()
    expect(onLeaveChat).toHaveBeenCalled()
    expect(onTalk).toHaveBeenCalledWith('p2')
    await waitFor(() =>
      expect(heard).toHaveBeenCalledWith('Make a task of my chat “Why is my Mac slow?”. What I said in it:\n\n> Why is my Mac slow?'),
    )
    await waitFor(() => expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: 'c1' }))
    expect(rows()).not.toContain('Why is my Mac slow?')
  })

  it('keeps the chat as it was, with why, where the coordinator doesn’t take it', async () => {
    const { client } = ours()
    withServices(
      <>
        <Home />
        <Coordinator projectId="p2" onWords={vi.fn()} takes={false} />
      </>,
      client,
    )
    await makeItATask()
    expect(await screen.findByText('Couldn’t hand “Why is my Mac slow?” to halyard. Its coordinator didn’t take the message.')).toBeTruthy()
    expect(client.markTaskDone).not.toHaveBeenCalled()
    expect(rows()).toContain('Why is my Mac slow?')
  })

  it('keeps the chat as it was, with why, where the person leaves the project before its coordinator had the message', async () => {
    const heard = vi.fn()
    const { client } = ours()
    // The project's screen, shown with its conversation still being read, until the person leaves it.
    const leaving = new EventTarget()
    function Project() {
      const [shown, setShown] = useState(true)
      useEffect(() => {
        const left = () => setShown(false)
        leaving.addEventListener('leave', left)
        return () => leaving.removeEventListener('leave', left)
      }, [])
      return shown ? <Shown projectId="p2" /> : null
    }
    withServices(
      <>
        <Home />
        <Project />
      </>,
      client,
    )
    await makeItATask()
    // Read from the chat's thread, the message waits for the project's conversation...
    await waitFor(() => expect(client.getThread).toHaveBeenCalled())
    await act(async () => {})
    act(() => void leaving.dispatchEvent(new Event('leave')))
    // ...which the person left before it was read: the chat is back, and the message never goes.
    expect(
      await screen.findByText('Couldn’t hand “Why is my Mac slow?” to halyard. The message didn’t reach its coordinator.'),
    ).toBeTruthy()
    expect(client.markTaskDone).not.toHaveBeenCalled()
    expect(rows()).toContain('Why is my Mac slow?')
    withServices(<Coordinator projectId="p2" onWords={heard} />, client)
    await act(async () => {})
    expect(heard).not.toHaveBeenCalled()
  })

  it('hands over all the person said in a chat longer than a page, read from its thread, not what the window holds', async () => {
    const heard = vi.fn()
    // The thread in pages: the newest first, each earlier one before the first item of the page after it.
    const oldest = { ...items.you('Spotlight seems stuck on a folder.'), sequence: 1 }
    const middle = [
      { ...items.says('Which folder?'), sequence: 2 },
      { ...items.you('The build output.'), sequence: 3 },
    ]
    const newest = [
      { ...items.says('Excluded it.'), sequence: 4 },
      { ...items.you('Thanks, make it a task.'), sequence: 5 },
    ]
    const getThread = vi.fn(async ({ threadId, before }: { threadId: string; before?: number }) =>
      snapshot({
        threadId,
        project: { id: HERE, name: 'This Mac' },
        task: { ...snapshot().task, id: 'c1', title: 'Why is my Mac slow?', scratch: true, phase: 'ready' },
        ...(before === undefined
          ? { items: newest, earlier: true }
          : before === 4
            ? { items: middle, earlier: true }
            : { items: [oldest], earlier: false }),
      }),
    )
    const { client } = ours({ getThread })
    withServices(
      <>
        <Home />
        <Coordinator projectId="p2" onWords={heard} />
      </>,
      client,
    )
    await waitFor(() => expect(rows()).toContain('Why is my Mac slow?'))
    // From the chat's row, never opened: the window has read none of its thread.
    expect(getThread).not.toHaveBeenCalled()
    await userEvent.click(list().getByRole('button', { name: /^Why is my Mac slow\?/ }))
    await userEvent.click(await within(screen.getByRole('main')).findByRole('button', { name: 'Chat options' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'halyard' }))
    await waitFor(() =>
      expect(heard).toHaveBeenCalledWith(
        [
          'Make a task of my chat “Why is my Mac slow?”. What I said in it:',
          '> Spotlight seems stuck on a folder.',
          '> The build output.',
          '> Thanks, make it a task.',
        ].join('\n\n'),
      ),
    )
  })

  it('hands nothing over, and keeps the chat, where nothing the person said is found in it', async () => {
    const heard = vi.fn()
    const getThread = vi.fn(async ({ threadId }: { threadId: string }) =>
      snapshot({
        threadId,
        project: { id: HERE, name: 'This Mac' },
        task: { ...snapshot().task, id: 'c1', title: 'Why is my Mac slow?', scratch: true, phase: 'ready' },
        items: [items.says('Hello.')],
        earlier: false,
      }),
    )
    const { client } = ours({ getThread })
    withServices(
      <>
        <Home />
        <Coordinator projectId="p2" onWords={heard} />
      </>,
      client,
    )
    await makeItATask()
    expect(
      await screen.findByText('Couldn’t hand “Why is my Mac slow?” to halyard. Nothing you said in it was found to hand over.'),
    ).toBeTruthy()
    expect(heard).not.toHaveBeenCalled()
    expect(client.markTaskDone).not.toHaveBeenCalled()
  })
})
