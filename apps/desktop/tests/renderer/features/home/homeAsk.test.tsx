import { createMemoryHistory, RouterProvider } from '@tanstack/react-router'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type Machine, type ProjectSummary, type TaskSummary } from '@althar/contracts'
import { Room } from '@althar/ui/foundations'

import { ServicesProvider } from '../../../../src/renderer/data/Services'

import { HomeView } from '../../../../src/renderer/features/home/HomeView'
import { useHome } from '../../../../src/renderer/features/home/useHome'
import { useStart } from '../../../../src/renderer/features/start/useStart'
import { makeRouter } from '../../../../src/renderer/router'
import { useCoordinatorShown, useCoordinatorWanted } from '../../../../src/renderer/shared/composer/openCoordinator'
import { fakeClient, home, project, task } from '../../../fixtures'
import { servicesFor, withServices } from '../../../render'

/*
 * The home's place to ask: an idea over the composer, where it goes and who
 * answers. Asked of a project, the words go to its coordinator and its
 * conversation opens; asked of no project, a chat on this computer starts,
 * open in the home from the press with the person's words, its task made and
 * the words sent behind it.
 */

const HERE = 'proj_here'
const halyard: ProjectSummary = { ...project, id: 'p2', name: 'halyard', slug: 'halyard', ink: 'rose' }
const machine = (chats: Machine['chats'] | null): Machine => ({
  system: 'macOS 26.1',
  cores: 8,
  memory: 32 * 1024 ** 3,
  disk: null,
  git: '2.43.0',
  ...(chats === null ? {} : { chats }),
})
const ourComputer = machine({ projectId: HERE, computer: 'This Mac' })

/** What a project's view hears said to its coordinator from elsewhere. */
function Coordinator({ projectId, onWords }: { projectId: string; onWords: (words: string | null) => void }) {
  useCoordinatorWanted(projectId, onWords)
  return null
}

/** The home, its open chat kept as the route keeps it. */
function Home({ onTalk = vi.fn() }: { onTalk?: (projectId: string) => void }) {
  const [chat, setChat] = useState<string | undefined>(undefined)
  return (
    <HomeView
      model={useHome()}
      start={useStart()}
      chat={chat}
      onOpenChat={setChat}
      onBack={() => setChat(undefined)}
      onProject={vi.fn()}
      onTalk={onTalk}
      onTask={vi.fn()}
    />
  )
}

const field = (name: string) => screen.findByRole<HTMLTextAreaElement>('textbox', { name })

describe('the home’s ask', () => {
  it('asks a project’s coordinator: the words go to it, and its conversation opens', async () => {
    const onTalk = vi.fn()
    const heard = vi.fn()
    const { client } = fakeClient({ getHome: vi.fn(async () => home({ projects: [project, halyard] })) })
    withServices(
      <>
        <Home onTalk={onTalk} />
        <Coordinator projectId="p1" onWords={heard} />
      </>,
      client,
    )
    // A home with no chats of its own asks the first project.
    const ask = await field('Ask anything in kestrel')
    expect(screen.getByRole('button', { name: 'Where it goes: kestrel' })).toBeTruthy()
    // Only a chat has who answers to pick.
    expect(screen.queryByRole('button', { name: /^Chat/ })).toBeNull()
    await userEvent.type(ask, 'Why does the build take so long?{Enter}')
    expect(heard).toHaveBeenCalledWith('Why does the build take so long?')
    expect(onTalk).toHaveBeenCalledWith('p1')
    expect(ask.value).toBe('')
    expect(client.startTask).not.toHaveBeenCalled()
  })

  it('brings the words back to the ask where the project’s conversation couldn’t take them', async () => {
    const { client } = fakeClient({ getHome: vi.fn(async () => home({ projects: [project, halyard] })) })
    // The project's screen, its conversation not read for good.
    function Failed() {
      useCoordinatorShown('p1', true)
      return null
    }
    withServices(<Home />, client)
    const ask = await field('Ask anything in kestrel')
    await userEvent.type(ask, 'Why does the build take so long?{Enter}')
    withServices(<Failed />, client)
    await waitFor(() => expect(ask.value).toBe('Why does the build take so long?'))
  })

  it('brings them back after what is written in the ask since', async () => {
    const { client } = fakeClient({ getHome: vi.fn(async () => home({ projects: [project, halyard] })) })
    function Failed() {
      useCoordinatorShown('p1', true)
      return null
    }
    withServices(<Home />, client)
    const ask = await field('Ask anything in kestrel')
    await userEvent.type(ask, 'Why does the build take so long?{Enter}')
    await userEvent.type(ask, 'And the tests?')
    withServices(<Failed />, client)
    await waitFor(() => expect(ask.value).toBe('And the tests?\n\nWhy does the build take so long?'))
  })

  it('goes where the person picks, and asks there again next time', async () => {
    const heard = vi.fn()
    const { client } = fakeClient({
      getMachine: vi.fn(async () => ourComputer),
      getHome: vi.fn(async () => home({ projects: [project, halyard] })),
    })
    const first = withServices(
      <>
        <Home />
        <Coordinator projectId="p2" onWords={heard} />
      </>,
      client,
    )
    // With a place for chats, no project is where it goes first.
    await field('Ask anything')
    await userEvent.click(await screen.findByRole('button', { name: 'Where it goes: No project' }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: /^halyard/ }))
    const ask = await field('Ask anything in halyard')
    await userEvent.type(ask, 'Which tests are slow?{Enter}')
    expect(heard).toHaveBeenCalledWith('Which tests are slow?')
    first.unmount()

    withServices(<Home />, client)
    expect(await field('Ask anything in halyard')).toBeTruthy()
  })

  it('puts an idea pressed in the composer, a sentence of its own', async () => {
    const { client } = fakeClient({ getMachine: vi.fn(async () => ourComputer) })
    withServices(<Home />, client)
    const ask = await field('Ask anything')
    const idea = await screen.findByRole('button', { name: /^Ask Althar to / })
    const words = (idea.getAttribute('aria-label') ?? '').replace(/^Ask Althar to /, '')
    await userEvent.click(idea)
    expect(ask.value).toBe(`${words.charAt(0).toUpperCase()}${words.slice(1)}`)
  })

  it('starts a chat with no project, open from the press with the words, and sends them once its task is made', async () => {
    let made: (summary: TaskSummary) => void = () => undefined
    const startTask = vi.fn(() => new Promise<TaskSummary>((resolve) => (made = resolve)))
    const { client } = fakeClient({ startTask, getMachine: vi.fn(async () => ourComputer) })
    withServices(<Home />, client)
    expect(await screen.findByRole('button', { name: 'Where it goes: No project' })).toBeTruthy()
    // Who answers a chat: the first agent that can, as the picker says it.
    expect(screen.getByRole('button', { name: /^Chat/ })).toBeTruthy()
    await userEvent.type(await field('Ask anything'), 'Why is my Mac slow since this morning?{Enter}')

    // At once: open in the middle, under the way back, with the words; first in the chats.
    expect(await screen.findByRole('button', { name: /^Back to Home/ })).toBeTruthy()
    expect(within(screen.getByRole('main')).getAllByText('Why is my Mac slow since this morning?').length).toBeGreaterThan(0)
    const list = screen.getByRole('region', { name: 'Chats' })
    expect(within(list).getByRole('button', { name: /^Why is my Mac slow since this morning\?, at work/ })).toBeTruthy()
    expect(startTask).toHaveBeenCalledWith({
      projectId: HERE,
      title: 'Why is my Mac slow since this morning?',
      steps: [{ key: 'implement', agentId: 'claude-code', model: null, effort: null, skipped: false }],
      chat: true,
      taskId: expect.stringMatching(/^task_/),
    })
    expect(client.send).not.toHaveBeenCalled()

    // Its task made, the words go to its thread.
    const [[asked]] = startTask.mock.calls as unknown as [[{ taskId: string }]]
    await act(async () => made({ ...task, id: asked.taskId, projectId: HERE, threadId: 'th_chat' }))
    await waitFor(() =>
      expect(client.send).toHaveBeenCalledWith({
        threadId: 'th_chat',
        body: 'Why is my Mac slow since this morning?',
        disposition: 'after_current',
      }),
    )
    expect(screen.getByRole('button', { name: /^Back to Home/ })).toBeTruthy()
  })

  it('brings the words back to the ask, with why, where the chat didn’t start', async () => {
    const startTask = vi.fn(async (): Promise<TaskSummary> => {
      throw new ApiError({ reason: 'Invalid', message: 'The place for chats is gone.' })
    })
    const { client } = fakeClient({ startTask, getMachine: vi.fn(async () => ourComputer) })
    withServices(<Home />, client)
    await userEvent.type(await field('Ask anything'), 'Why is my Mac slow?{Enter}')
    expect(await screen.findByText('Couldn’t start the chat. The place for chats is gone.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Back to Home/ })).toBeNull()
    expect((await field('Ask anything')).value).toBe('Why is my Mac slow?')
    expect(within(screen.getByRole('region', { name: 'Chats' })).queryByRole('button', { name: /^Why is my Mac slow/ })).toBeNull()
    expect(client.send).not.toHaveBeenCalled()
  })
})

describe('the home’s ask, in the window', () => {
  it('takes the person to the project’s conversation, where its coordinator starts and is told the words', async () => {
    const { client } = fakeClient({ getHome: vi.fn(async () => home()) })
    const services = servicesFor(client)
    const router = makeRouter({ client, cache: services.cache, synced: services.synced }, createMemoryHistory({ initialEntries: ['/'] }))
    render(
      <ServicesProvider value={services}>
        <RouterProvider router={router} />
      </ServicesProvider>,
    )
    await userEvent.type(await field('Ask anything in kestrel'), 'Why does the build take so long?{Enter}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/projects/p1'))
    expect(router.state.location.search).toMatchObject({ room: Room.Talk })
    await waitFor(() =>
      expect(client.send).toHaveBeenCalledWith({ threadId: 'thc', body: 'Why does the build take so long?', disposition: 'after_current' }),
    )
    expect(client.startSession).toHaveBeenCalled()
    expect((await screen.findAllByText('Why does the build take so long?')).length).toBeGreaterThan(0)
  })
})
