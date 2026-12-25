import { notifyManager, useQuery } from '@tanstack/react-query'
import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type ProjectRepository, type Runnable } from '@althar/contracts'

import type { Client } from '../../../../src/renderer/data/client'
import { reads } from '../../../../src/renderer/data/reads'
import { RunningSection, SHOWN, setupLine } from '../../../../src/renderer/features/projectSettings/RunningSection'
import { fakeClient, repositories, runnables } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * A project's settings on what Run starts, how each repository's task folders get ready and go, and where its work
 * goes, drawn before its coordinator or repositories are read. How its branches are named and a task ends are its
 * Tasks.
 */

const show = (props: Partial<Parameters<typeof RunningSection>[0]> = {}, client = fakeClient().client) => {
  const view = withServices(
    <RunningSection
      projectId="p1"
      project="kestrel"
      runnables={null}
      repositories={null}
      worktrees={null}
      onWorksIn={vi.fn()}
      {...props}
    />,
    client,
  )
  return { ...view, client }
}

const listed = () => within(screen.getByRole('list', { name: 'What Run starts' })).getAllByRole('listitem')

const many: ReadonlyArray<Runnable> = Array.from({ length: SHOWN + 3 }, (_, at) => ({
  id: `rnbl_${at}`,
  name: `Lab ${at}`,
  command: `bun run lab:${at}`,
  repository: 'kestrel-api',
  own: false,
  from: 'agent',
}))

describe('the running section', () => {
  it('lists nothing to run before the coordinator and repositories are read, and says where worktrees will be', () => {
    show()
    expect(screen.getByText('Made with its first task')).toBeTruthy()
    expect(screen.queryByRole('list', { name: 'What Run starts' })).toBeNull()
    expect(screen.queryByText('Nothing to run yet')).toBeNull()
    expect(screen.queryByText('Setup and teardown')).toBeNull()
    expect(screen.queryByText('Branch names')).toBeNull()
  })

  it('says there is nothing to run yet once it is read', () => {
    show({ runnables: [] })
    expect(screen.getByText('Nothing to run yet')).toBeTruthy()
  })

  it('says where its tasks’ worktrees are', () => {
    show({ worktrees: '/Users/me/Althar/kestrel' })
    expect(screen.getByText('~/Althar/kestrel')).toBeTruthy()
  })

  it('goes to where its work’s place is set, and says when it is the person’s own checkout', async () => {
    const onWorksIn = vi.fn()
    show({ worktrees: '/Users/me/Althar/kestrel', worksIn: 'checkout', onWorksIn })
    expect(screen.getByText('Your own checkout')).toBeTruthy()
    expect(screen.queryByText('~/Althar/kestrel')).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Change' }))
    expect(onWorksIn).toHaveBeenCalledOnce()
  })

  it('tags the first as what Run starts, a named one over its command, and says who kept each', () => {
    show({ runnables })
    const [first, second] = listed()
    expect(first?.textContent).toContain('bun run dev')
    expect(within(first!).getByText('Run')).toBeTruthy()
    expect(within(first!).getByText('worked out')).toBeTruthy()
    expect(within(second!).queryByText('Run')).toBeNull()
    expect(within(second!).getByText('Storybook')).toBeTruthy()
    expect(within(second!).getByText('bun --filter @kestrel/ui storybook')).toBeTruthy()
    expect(within(second!).getByText('yours')).toBeTruthy()
  })

  it('makes one what Run starts, at once, and keeps the order', async () => {
    const { client } = show({ runnables })
    await userEvent.click(screen.getByRole('button', { name: 'Make Storybook what Run starts' }))
    expect(listed()[0]?.textContent).toContain('Storybook')
    expect(client.orderRunnables).toHaveBeenCalledWith({ projectId: 'p1', ids: ['rnbl_storybook', 'rnbl_dev'] })
  })

  it('puts a refused order back, and keeps it back once the error goes, while a second try shows at once', async () => {
    const refuse = vi
      .fn()
      .mockRejectedValueOnce(new ApiError({ reason: 'Conflict', message: 'Its order changed elsewhere.' }))
      .mockResolvedValue({})
    const { client } = show({ runnables }, fakeClient({ orderRunnables: refuse }).client)
    await userEvent.click(screen.getByRole('button', { name: 'Make Storybook what Run starts' }))
    // Refused: what is kept shows again, with why.
    await waitFor(() => expect(listed()[0]?.textContent).toContain('bun run dev'))
    expect(await screen.findByText('Its order changed elsewhere.')).toBeTruthy()
    // Tried again: shown at once, the error gone with it, and not undone by the first's answer.
    await userEvent.click(screen.getByRole('button', { name: 'Make Storybook what Run starts' }))
    expect(listed()[0]?.textContent).toContain('Storybook')
    await waitFor(() => expect(client.orderRunnables).toHaveBeenCalledTimes(2))
    await waitFor(() => expect(screen.queryByText('Its order changed elsewhere.')).toBeNull())
    expect(listed()[0]?.textContent).toContain('Storybook')
  })

  it('doesn’t bring a refused order back when another press clears the error', async () => {
    const refuse = vi.fn().mockRejectedValue(new ApiError({ reason: 'Conflict', message: 'Its order changed elsewhere.' }))
    show({ runnables: many }, fakeClient({ orderRunnables: refuse }).client)
    await userEvent.click(screen.getByRole('button', { name: 'Make Lab 3 what Run starts' }))
    expect(await screen.findByText('Its order changed elsewhere.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Take out Lab 4' }))
    await waitFor(() => expect(screen.queryByText('Its order changed elsewhere.')).toBeNull())
    expect(listed()[0]?.textContent).toContain('Lab 0')
  })

  it('keeps the latest of two orders under way until a read after its answer, whatever reads come between', async () => {
    // Each order answers when the test says, and what it runs is read again when the test says: late, out of step.
    const answers: Array<() => void> = []
    const client = fakeClient({ orderRunnables: vi.fn(() => new Promise<void>((done) => answers.push(() => done()))) }).client
    let readAgain: (read: ReadonlyArray<Runnable>) => void = () => {}
    function Read() {
      const [read, setRead] = useState(runnables)
      readAgain = setRead
      return <RunningSection projectId="p1" project="kestrel" runnables={read} repositories={null} worktrees={null} onWorksIn={vi.fn()} />
    }
    withServices(<Read />, client)
    const devFirst = runnables
    const storybookFirst = [runnables[1]!, runnables[0]!]
    await userEvent.click(screen.getByRole('button', { name: 'Make Storybook what Run starts' }))
    await userEvent.click(screen.getByRole('button', { name: 'Make bun run dev what Run starts' }))
    // The second shows, though it matches what was read before either.
    expect(listed()[0]?.textContent).toContain('bun run dev')
    // The first's answer, and the read after it: the second is still under way, so it still shows.
    await act(async () => answers[0]?.())
    act(() => readAgain(storybookFirst))
    expect(listed()[0]?.textContent).toContain('bun run dev')
    // The second's answer: it shows until a read after it.
    await act(async () => answers[1]?.())
    expect(listed()[0]?.textContent).toContain('bun run dev')
    // Read after it: what it runs shows as read, here as the second order put it.
    act(() => readAgain(devFirst))
    expect(listed()[0]?.textContent).toContain('bun run dev')
    // And a later read, from elsewhere, shows as read: nothing put is left over it.
    act(() => readAgain(storybookFirst))
    expect(listed()[0]?.textContent).toContain('Storybook')
  })

  it('moves one up a place at once', async () => {
    const { client } = show({ runnables: many })
    await userEvent.click(screen.getByRole('button', { name: 'Move Lab 3 up' }))
    expect(listed()[2]?.textContent).toContain('Lab 3')
    expect(client.orderRunnables).toHaveBeenCalledWith({
      projectId: 'p1',
      ids: ['rnbl_0', 'rnbl_1', 'rnbl_3', 'rnbl_2', ...many.slice(4).map((one) => one.id)],
    })
    // The second's way up is to be what Run starts.
    expect(screen.queryByRole('button', { name: 'Move Lab 1 up' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Make Lab 0 what Run starts' })).toBeNull()
  })

  it('shows the first few of a long list until all are asked for', async () => {
    show({ runnables: many })
    expect(listed()).toHaveLength(SHOWN)
    await userEvent.click(screen.getByRole('button', { name: `All ${many.length}` }))
    expect(listed()).toHaveLength(many.length)
    await userEvent.click(screen.getByRole('button', { name: 'Fewer' }))
    expect(listed()).toHaveLength(SHOWN)
  })

  it('adds and changes what it runs in their dialogs', async () => {
    show({ runnables })
    await userEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(await screen.findByRole('dialog', { name: 'Add something to run' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    await userEvent.click(screen.getByRole('button', { name: 'Change Storybook' }))
    expect(await screen.findByRole('dialog', { name: 'Edit Storybook' })).toBeTruthy()
  })

  it('takes one out at once, and says what went wrong in the list, where no dialog is open to say it', async () => {
    const client = fakeClient({
      dropRunnable: vi.fn(async () => {
        throw new ApiError({ reason: 'RunnableFailed', message: 'The runtime is restarting.' })
      }),
    }).client
    show({ runnables }, client)
    await userEvent.click(screen.getByRole('button', { name: 'Take out Storybook' }))
    await waitFor(() => expect(screen.getByText('The runtime is restarting.')).toBeTruthy())
    expect(listed()).toHaveLength(2)
  })

  it('says each repository’s setup in a line, and whose an agent recorded', () => {
    show({ repositories })
    const items = within(screen.getByRole('list', { name: 'Setup and teardown' })).getAllByRole('listitem')
    expect(items).toHaveLength(3)
    expect(items[0]?.textContent).toContain('bun install --frozen-lockfile · 1 file copied')
    expect(within(items[0]!).getByText('By an agent')).toBeTruthy()
    expect(items[1]?.textContent).toContain('Nothing to set up')
  })

  it('opens a repository’s setup in place of the page, changes a line of it, and goes back', async () => {
    // Kept only once the runtime answers, which it hasn't yet.
    const { client } = show({ repositories, runnables }, fakeClient({ setRepository: vi.fn(() => new Promise<void>(() => {})) }).client)
    await userEvent.click(screen.getByRole('button', { name: /^kestrel-api/ }))
    expect(screen.getByRole('heading', { name: 'kestrel-api' })).toBeTruthy()
    expect(screen.queryByRole('list', { name: 'What Run starts' })).toBeNull()
    expect(screen.getByText('Recorded by an agent as it set a task up; yours once you change it')).toBeTruthy()

    const commands = within(screen.getByRole('region', { name: 'Then it runs, in order' }))
    await userEvent.click(commands.getByRole('button', { name: 'bun install --frozen-lockfile' }))
    await userEvent.type(commands.getByRole('textbox', { name: 'The command' }), ' --silent{Enter}')
    // The person's at once, before it is kept.
    expect(screen.getByText('Yours: an agent asks before it changes it')).toBeTruthy()
    expect(commands.getByRole('button', { name: 'bun install --frozen-lockfile --silent' })).toBeTruthy()
    await waitFor(() =>
      expect(client.setRepository).toHaveBeenCalledWith({
        projectId: 'p1',
        repositoryId: 'repo_api',
        setup: { copy: ['.env'], commands: ['bun install --frozen-lockfile --silent'], teardown: [] },
      }),
    )

    await userEvent.click(screen.getByRole('button', { name: 'Running' }))
    expect(screen.getByRole('list', { name: 'What Run starts' })).toBeTruthy()
  })

  it('builds a change on the read after the last one, even before the screen has heard that read', async () => {
    const changed: ReadonlyArray<ProjectRepository> = repositories.map((one) =>
      one.id !== 'repo_api'
        ? one
        : { ...one, setup: { copy: ['.env'], commands: ['bun install --frozen-lockfile', 'bun test'], by: 'person' } },
    )
    const getRepositories = vi.fn<Client['getRepositories']>().mockResolvedValueOnce(repositories).mockResolvedValue(changed)
    const setRepository = vi.fn<Client['setRepository']>(async () => undefined)
    const client = fakeClient({ getRepositories, setRepository }).client
    // The section as its page gives it the repositories: from the window's read of them.
    const Page = () => (
      <RunningSection
        {...{ projectId: 'p1', project: 'kestrel', runnables, worktrees: null, onWorksIn: vi.fn() }}
        repositories={useQuery(reads(client).repositories('p1')).data ?? null}
      />
    )
    withServices(<Page />, client)
    await userEvent.click(await screen.findByRole('button', { name: /^kestrel-api/ }))
    const commands = within(screen.getByRole('region', { name: 'Then it runs, in order' }))
    // What reads the cache hears of a read a moment after it lands: held here, so the person acts in between.
    const heard: Array<() => void> = []
    notifyManager.setScheduler((tell) => void heard.push(tell))
    try {
      await userEvent.click(commands.getByRole('button', { name: 'Add a command' }))
      await userEvent.type(commands.getByRole('textbox', { name: 'Add a command' }), 'bun test{Enter}{Escape}')
      // Kept, and read back.
      await waitFor(() => expect(heard.length).toBeGreaterThan(0))
      await act(async () => {
        for (let hop = 0; hop < 10; hop++) await Promise.resolve()
      })
      expect(commands.getAllByRole('button', { name: /^bun / }).map((one) => one.textContent)).toEqual([
        'bun install --frozen-lockfile',
        'bun test',
      ])
      const copied = within(screen.getByRole('region', { name: 'Copied in from your checkout' }))
      await userEvent.click(copied.getByRole('button', { name: 'Add a file' }))
      await userEvent.type(copied.getByRole('textbox', { name: 'Add a file' }), '.env.local{Enter}')
      expect(setRepository).toHaveBeenLastCalledWith({
        projectId: 'p1',
        repositoryId: 'repo_api',
        setup: { copy: ['.env', '.env.local'], commands: ['bun install --frozen-lockfile', 'bun test'], teardown: [] },
      })
    } finally {
      notifyManager.setScheduler((tell) => setTimeout(tell, 0))
      await act(async () => {
        for (const tell of heard) tell()
      })
    }
  })

  it('hands a setup back for an agent to record again, and says why a change didn’t hold', async () => {
    let refuse: (reason: unknown) => void = () => {}
    const client = fakeClient({
      setRepository: vi.fn(
        () =>
          new Promise<void>((_, reject) => {
            refuse = reject
          }),
      ),
    }).client
    show({ repositories }, client)
    await userEvent.click(screen.getByRole('button', { name: /^kestrel-api/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Let an agent record it again' }))
    await userEvent.click(screen.getByRole('button', { name: 'Clear it' }))
    // Handed back at once.
    expect(screen.getByText('An agent records one as it first sets a task up')).toBeTruthy()
    expect(client.setRepository).toHaveBeenCalledWith({ projectId: 'p1', repositoryId: 'repo_api', setup: null })
    // Refused: as it was, and why.
    refuse(new ApiError({ reason: 'Invalid', message: 'The runtime is restarting.' }))
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('The runtime is restarting.'))
    expect(screen.getByText('Recorded by an agent as it set a task up; yours once you change it')).toBeTruthy()
  })
})

describe('a setup in a line', () => {
  it('says what it runs and copies, and whether anything is undone as its folder goes', () => {
    expect(setupLine(null)).toBe('Nothing to set up')
    expect(setupLine({ by: 'person', copy: [], commands: [], teardown: [] })).toBe('Nothing to set up')
    expect(setupLine({ by: 'agent', copy: ['.env', '.env.local'], commands: ['a', 'b'], teardown: ['c'] })).toBe(
      '2 commands · 2 files copied · undone as it goes',
    )
  })
})
