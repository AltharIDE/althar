import { act, fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type BoardTask, type CodeFound } from '@althar/contracts'
import { Room } from '@althar/ui/foundations'

import { useBoard } from '../../../../src/renderer/features/board/useBoard'
import { useConnections } from '../../../../src/renderer/features/connections/useConnections'
import { ProjectView } from '../../../../src/renderer/features/project/ProjectView'
import { useProject } from '../../../../src/renderer/features/project/useProject'
import { card, coordinatorSnapshot, fakeClient, items, snapshot, task } from '../../../fixtures'
import { useSettingsOf, withServices } from '../../../render'

function Project({ onTask = vi.fn(), room = Room.Talk }: { onTask?: (threadId: string) => void; room?: Room } = {}) {
  return (
    <ProjectView
      model={useProject('p1')}
      board={useBoard('p1')}
      connections={useConnections()}
      settings={useSettingsOf('p1')}
      onTask={onTask}
      room={room}
    />
  )
}

const aside: BoardTask = {
  ...card(),
  taskId: 'a1',
  threadId: 'tha',
  title: 'Retry',
  phase: 'ready',
  scratch: true,
  state: 'active',
  // Started just now, on the real clock the project reads: a fixed date drops it to the older asides a week later.
  createdAt: new Date().toISOString(),
  settledAt: null,
  changed: null,
  here: [],
}

/** Opens an aside from the pill over the conversation: its menu lists them all. */
const openAside = async (name: string | RegExp) => {
  await userEvent.click(await screen.findByRole('tab', { name: 'Coordinator', selected: true }))
  await userEvent.click(await screen.findByRole('option', { name: typeof name === 'string' ? new RegExp(`^${name}`) : name }))
}

describe('asides in the project’s conversation', () => {
  it.each([Room.Both, Room.Talk])('opens a file from the selected aside in layout %s', async (room) => {
    const file: CodeFound = {
      kind: 'file',
      name: 'index.md',
      path: 'index.md',
      byName: false,
      bytes: 12,
      lines: 1,
      content: 'text',
      changed: null,
      since: null,
    }
    const thread = snapshot()
    const { client } = fakeClient({
      getBoard: vi.fn(async () => ({ cursor: 1, tasks: [aside], calls: [], settledTotal: 0 })),
      getThread: vi.fn(async () => ({
        ...thread,
        threadId: aside.threadId,
        task: { ...thread.task, id: aside.taskId, scratch: true },
        items: [items.says('Read `index.md`.')],
      })),
      findCode: vi.fn(async ({ messages }: { messages: ReadonlyArray<unknown> }) => ({
        place: { kind: 'task' as const, repositories: [] },
        messages: messages.map(() => ({ found: [file] })),
      })),
    })
    withServices(<Project room={room} />, client)
    await openAside('Retry')
    await userEvent.click(await screen.findByRole('button', { name: 'Open index.md' }))
    expect(screen.getByRole('complementary', { name: 'index.md' })).toBeTruthy()
    await userEvent.click(screen.getByRole('tab', { name: 'Coordinator' }))
    expect(screen.queryByRole('complementary', { name: 'index.md' })).toBeNull()
  })

  it('starts from the project’s composer, sends to the aside, and returns to the coordinator', async () => {
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.says('The coordinator is here.')] })),
      startTask: vi.fn(async () => ({ ...task, id: 'a1', threadId: 'tha' })),
      getThread: vi.fn(async () => {
        const thread = snapshot()
        return { ...thread, threadId: 'tha', task: { ...thread.task, id: 'a1', scratch: true }, items: [items.says('The aside is here.')] }
      }),
    })
    withServices(<Project />, client)
    await screen.findByText('The coordinator is here.')
    await userEvent.click(await screen.findByRole('button', { name: 'New aside' }))
    const composer = await screen.findByRole('textbox', { name: 'Ask on the side' })
    await userEvent.type(composer, 'Why twice?{Enter}')
    expect((await screen.findAllByText('The aside is here.')).length).toBeGreaterThan(0)
    expect(client.send).toHaveBeenCalledWith({ threadId: 'tha', body: 'Why twice?', disposition: 'after_current' })
    expect(client.renameTask).toHaveBeenCalledWith({ taskId: expect.stringMatching(/^task_/), title: 'Why twice?' })
    await userEvent.click(screen.getByRole('tab', { name: 'Coordinator' }))
    expect(await screen.findByText('The coordinator is here.')).toBeTruthy()
    expect(screen.queryByText('The aside is here.')).toBeNull()
  })

  it('offers images in the coordinator’s composer but not in a new aside’s, whose first words go as words only', async () => {
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.says('The coordinator is here.')] })),
    })
    withServices(<Project />, client)
    await screen.findByText('The coordinator is here.')
    expect(await screen.findByRole('button', { name: 'Add files' })).toBeTruthy()
    await userEvent.click(await screen.findByRole('button', { name: 'New aside' }))
    await screen.findByRole('textbox', { name: 'Ask on the side' })
    expect(screen.queryByRole('button', { name: 'Add files' })).toBeNull()
  })

  it('returns refused words to the new aside’s composer and dismisses the error before a retry', async () => {
    const { client } = fakeClient({
      startTask: vi.fn(async () => ({ ...task, id: 'a1', threadId: 'tha' })),
      send: vi.fn(async () => {
        throw new ApiError({ reason: 'conflict', message: 'The lead signed out.' })
      }),
    })
    withServices(<Project />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'New aside' }))
    const composer = await screen.findByRole('textbox', { name: 'Ask on the side' })
    await userEvent.type(composer, 'Keep these words{Enter}')
    expect(await screen.findByRole('alert')).toHaveProperty('textContent', 'Couldn’t start the aside. The lead signed out. Dismiss')
    expect(composer).toHaveProperty('value', 'Keep these words')
    await userEvent.click(screen.getByRole('button', { name: 'Dismiss' }))
    expect(screen.queryByRole('alert')).toBeNull()
    vi.mocked(client.send).mockResolvedValueOnce(undefined)
    fireEvent.keyDown(composer, { key: 'Enter', code: 'Enter' })
    await waitFor(() => expect(client.send).toHaveBeenCalledTimes(2))
  })

  it('returns refused words after what the person has written since', async () => {
    let refuse: (why: Error) => void = () => undefined
    const { client } = fakeClient({
      startTask: vi.fn(async () => ({ ...task, id: 'a1', threadId: 'tha' })),
      send: vi.fn(() => new Promise<never>((_, reject) => (refuse = reject))),
    })
    withServices(<Project />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'New aside' }))
    const composer = await screen.findByRole('textbox', { name: 'Ask on the side' })
    await userEvent.type(composer, 'Keep these words{Enter}')
    await waitFor(() => expect(client.send).toHaveBeenCalledTimes(1))
    await userEvent.type(composer, 'And these')
    await act(async () => refuse(new ApiError({ reason: 'conflict', message: 'The lead signed out.' })))
    expect(composer).toHaveProperty('value', 'And these\n\nKeep these words')
  })

  describe('a picture beside its first words', () => {
    const png = new Uint8Array([
      0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 2, 0, 0, 0, 2,
    ])
    /** A new aside open, its composer with a picture pasted in it. */
    const pasted = async () => {
      await userEvent.click(await screen.findByRole('button', { name: 'New aside' }))
      const composer = await screen.findByRole('textbox', { name: 'Ask on the side' })
      fireEvent.paste(composer, { clipboardData: { files: [new File([png], '', { type: 'image/png' })], types: ['Files'] } })
      await waitFor(() => expect(screen.getByRole('img', { name: 'Pasted image' })).toBeTruthy())
      return composer
    }
    const images = [{ data: Buffer.from(png).toString('base64'), name: 'Pasted image' }]

    it('goes with them, with or without words', async () => {
      const { client } = fakeClient({ startTask: vi.fn(async () => ({ ...task, id: 'a1', threadId: 'tha' })) })
      withServices(<Project />, client)
      const composer = await pasted()
      await userEvent.type(composer, 'Why so wide?{Enter}')
      await waitFor(() => expect(client.send).toHaveBeenCalledOnce())
      expect(vi.mocked(client.send).mock.lastCall).toEqual([
        { threadId: 'tha', body: 'Why so wide?', disposition: 'after_current', images },
      ])
      expect(screen.queryByRole('list', { name: '1 attachment to send' })).toBeNull()
      await userEvent.click(screen.getByRole('tab', { name: 'Coordinator' }))
      fireEvent.keyDown(await pasted(), { key: 'Enter', code: 'Enter' })
      await waitFor(() => expect(client.send).toHaveBeenCalledTimes(2))
      expect(client.send).toHaveBeenLastCalledWith({ threadId: 'tha', body: '', disposition: 'after_current', images })
      expect(client.renameTask).toHaveBeenLastCalledWith({ taskId: expect.any(String), title: 'Pasted image' })
    })

    it('comes back with them where they couldn’t go', async () => {
      const { client } = fakeClient({
        startTask: vi.fn(async () => ({ ...task, id: 'a1', threadId: 'tha' })),
        send: vi.fn(async () => {
          throw new ApiError({ reason: 'conflict', message: 'The lead signed out.' })
        }),
      })
      withServices(<Project />, client)
      const composer = await pasted()
      await userEvent.type(composer, 'Why so wide?{Enter}')
      expect(await screen.findByRole('alert')).toBeTruthy()
      expect(composer).toHaveProperty('value', 'Why so wide?')
      expect(screen.getByRole('list', { name: '1 attachment to send' })).toBeTruthy()
    })

    it('goes after the start where + couldn’t start it, as a start carries words alone', async () => {
      const { client } = fakeClient({
        startTask: vi
          .fn()
          .mockRejectedValueOnce(new ApiError({ reason: 'conflict', message: 'Signed out.' }))
          .mockResolvedValue({ ...task, id: 'a2', threadId: 'thb' }),
      })
      withServices(<Project />, client)
      const composer = await pasted()
      await userEvent.type(composer, 'Why so wide?{Enter}')
      await waitFor(() => expect(client.send).toHaveBeenCalledOnce())
      expect(vi.mocked(client.send).mock.lastCall).toEqual([
        { threadId: 'thb', body: 'Why so wide?', disposition: 'after_current', images },
      ])
      expect(client.startTask).toHaveBeenLastCalledWith(expect.not.objectContaining({ description: expect.anything() }))
    })
  })

  it('quotes the coordinator in the new composer, and lets the person drop that quote', async () => {
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.you('Where?'), items.says('It retries in two places.')] })),
    })
    withServices(<Project />, client)
    const message = await screen.findByText('It retries in two places.')
    const range = document.createRange()
    range.selectNodeContents(message)
    range.getBoundingClientRect = () => new DOMRect(10, 20, 100, 20)
    const selection = document.getSelection()
    selection?.removeAllRanges()
    selection?.addRange(range)
    fireEvent.mouseUp(document)
    await userEvent.click(await screen.findByRole('button', { name: 'Ask in an aside' }))
    await screen.findByRole('textbox', { name: 'Ask about this, on the side' })
    await userEvent.click(screen.getByRole('button', { name: 'Drop the quote' }))
    expect(await screen.findByRole('textbox', { name: 'Ask on the side' })).toBeTruthy()
  })

  it('answers an aside that waits on the person from its card in the coordinator’s thread, in place, with its pill', async () => {
    const waiting: BoardTask = { ...aside, phase: 'waiting' }
    const onTask = vi.fn()
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () =>
        coordinatorSnapshot({
          items: [
            items.says('An aside on Scratch looks into it.'),
            items.card({ ...card(), taskId: 'a1', threadId: 'tha', title: 'Retry', phase: 'waiting', scratch: true }),
          ],
        }),
      ),
      getBoard: vi.fn(async () => ({ cursor: 1, tasks: [waiting], calls: [], settledTotal: 0 })),
      getThread: vi.fn(async () => {
        const thread = snapshot()
        return { ...thread, threadId: 'tha', task: { ...thread.task, id: 'a1', scratch: true }, items: [items.says('May I read it?')] }
      }),
    })
    withServices(<Project onTask={onTask} />, client)
    expect(await screen.findByText('Aside on Scratch')).toBeTruthy()
    await userEvent.click(await screen.findByRole('button', { name: /Answer/ }))
    expect(await screen.findByText('May I read it?')).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Retry' })).toBeTruthy()
    expect(onTask).not.toHaveBeenCalled()
  })

  it('opens an existing aside, clears it immediately, and restores a refused clear in the pill’s menu', async () => {
    const { promise, reject } = Promise.withResolvers<void>()
    const { client } = fakeClient({
      getBoard: vi.fn(async () => ({ cursor: 1, tasks: [aside], calls: [], settledTotal: 0 })),
      getThread: vi.fn(async () => {
        const thread = snapshot()
        return { ...thread, threadId: 'tha', task: { ...thread.task, id: 'a1', scratch: true }, items: [items.says('The aside answered.')] }
      }),
      markTaskDone: vi.fn(() => promise),
    })
    withServices(<Project />, client)
    await openAside('Retry')
    await screen.findByText('The aside answered.')
    await userEvent.click(screen.getByRole('button', { name: 'Clear Retry' }))
    expect(screen.queryByRole('tab', { name: 'Retry' })).toBeNull()
    expect(screen.queryByText('The aside answered.')).toBeNull()
    await act(async () => reject(new ApiError({ reason: 'conflict', message: 'Still at work.' })))
    await userEvent.click(screen.getByRole('tab', { name: 'Coordinator', selected: true }))
    expect(await screen.findByRole('option', { name: /^Retry/ })).toBeTruthy()
    await userEvent.keyboard('{Escape}')
    expect(await screen.findByRole('alert')).toHaveProperty('textContent', 'Couldn’t clear “Retry”. Still at work. Dismiss')
  })
})
