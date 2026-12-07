import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { ThreadSnapshot } from '@althar/contracts'

import { opens, REST, useReadChosen, useReadOnIntent } from '../../../src/renderer/data/intent'
import { keys } from '../../../src/renderer/data/reads'
import { ServicesProvider } from '../../../src/renderer/data/Services'
import { keptStoreOf } from '../../../src/renderer/features/tabs/kept'
import { fakeClient, project, snapshot } from '../../fixtures'
import { servicesFor } from '../../render'

function Window({ chosen }: { chosen?: string }) {
  useReadOnIntent()
  useReadChosen(chosen)
  return (
    <>
      <article {...opens('th1')}>
        <button type="button">Open the first</button>
      </article>
      <button type="button" {...opens('th2')}>
        Open the second
      </button>
      <button type="button" {...opens('co1')}>
        Talk to the coordinator
      </button>
      <p>Nothing to open</p>
    </>
  )
}

const opened = () => {
  const getThread = vi.fn(async ({ threadId }: { threadId: string }) => snapshot({ threadId }) as ThreadSnapshot)
  const services = servicesFor(fakeClient({ getThread }).client)
  // The projects the window holds, which say which threads are tasks'.
  services.cache.setQueryData(keys.projects, { cursor: 0, projects: [{ ...project, coordinatorThreadId: 'co1' }] })
  const shown = render(
    <ServicesProvider value={services}>
      <Window />
    </ServicesProvider>,
  )
  const choose = (chosen: string | undefined) =>
    shown.rerender(
      <ServicesProvider value={services}>
        <Window {...(chosen === undefined ? {} : { chosen })} />
      </ServicesProvider>,
    )
  const ahead = () => keptStoreOf(services.client).get().ahead?.key ?? null
  return { getThread, cache: services.cache, choose, ahead }
}

const read = (getThread: ReturnType<typeof opened>['getThread']) => getThread.mock.calls.map(([asked]) => asked.threadId)

describe('a task read ahead as the person reaches for it', () => {
  beforeEach(() => void vi.useFakeTimers())
  afterEach(() => void vi.useRealTimers())

  it('reads the task the pointer rests on once it has stayed, from whatever in it the pointer is over', async () => {
    const { getThread } = opened()
    fireEvent.pointerOver(screen.getByRole('button', { name: 'Open the first' }))
    await act(() => vi.advanceTimersByTimeAsync(REST - 1))
    expect(read(getThread)).toEqual([])
    await act(() => vi.advanceTimersByTimeAsync(1))
    expect(read(getThread)).toEqual(['th1'])
  })

  it('draws the screen of a task read as the pointer rests on it, once read, and of none it moved off meanwhile', async () => {
    const { ahead } = opened()
    fireEvent.pointerOver(screen.getByRole('button', { name: 'Open the first' }))
    await act(() => vi.advanceTimersByTimeAsync(REST))
    expect(ahead()).toBe('thread:th1')
    fireEvent.pointerOver(screen.getByRole('button', { name: 'Open the second' }))
    await act(() => vi.advanceTimersByTimeAsync(REST - 1))
    // Moved off before its read is under way, and before it has landed: nothing of the second is drawn.
    fireEvent.pointerOver(screen.getByText('Nothing to open'))
    await act(() => vi.advanceTimersByTimeAsync(REST * 2))
    expect(ahead()).toBe('thread:th1')
  })

  it('reads a pressed task at once but draws nothing ahead: its click follows too soon', async () => {
    const { getThread, ahead } = opened()
    fireEvent.pointerDown(screen.getByRole('button', { name: 'Open the second' }))
    await act(() => vi.advanceTimersByTimeAsync(0))
    expect(read(getThread)).toEqual(['th2'])
    expect(ahead()).toBeNull()
  })

  it('never reads a project’s own conversation as a task’s: it opens as its project', async () => {
    const { getThread, ahead } = opened()
    const coordinator = screen.getByRole('button', { name: 'Talk to the coordinator' })
    fireEvent.pointerOver(coordinator)
    await act(() => vi.advanceTimersByTimeAsync(REST * 2))
    fireEvent.pointerDown(coordinator)
    expect(read(getThread)).toEqual([])
    expect(ahead()).toBeNull()
  })

  it('reads nothing for a pointer passing over on its way elsewhere', async () => {
    const { getThread } = opened()
    fireEvent.pointerOver(screen.getByRole('button', { name: 'Open the first' }))
    await act(() => vi.advanceTimersByTimeAsync(REST / 2))
    fireEvent.pointerOver(screen.getByText('Nothing to open'))
    await act(() => vi.advanceTimersByTimeAsync(REST * 2))
    expect(read(getThread)).toEqual([])
  })

  it('reads at once on a press, and once only for a task the window holds', async () => {
    const { getThread } = opened()
    const second = screen.getByRole('button', { name: 'Open the second' })
    fireEvent.pointerDown(second)
    expect(read(getThread)).toEqual(['th2'])
    await act(() => vi.advanceTimersByTimeAsync(REST * 2))
    fireEvent.pointerOver(screen.getByText('Nothing to open'))
    fireEvent.pointerDown(second)
    await act(() => vi.advanceTimersByTimeAsync(REST * 2))
    expect(read(getThread)).toEqual(['th2'])
  })

  it('reads again a task the feed said is out of date', async () => {
    const { getThread, cache } = opened()
    const second = screen.getByRole('button', { name: 'Open the second' })
    fireEvent.pointerDown(second)
    await act(() => vi.advanceTimersByTimeAsync(0))
    await act(() => cache.invalidateQueries({ queryKey: keys.thread('th2'), refetchType: 'none' }))
    fireEvent.pointerOver(screen.getByText('Nothing to open'))
    fireEvent.pointerDown(second)
    expect(read(getThread)).toEqual(['th2', 'th2'])
  })

  it('reads the task the keys bring focus to once it stays there', async () => {
    const { getThread } = opened()
    fireEvent.focusIn(screen.getByRole('button', { name: 'Open the second' }))
    await act(() => vi.advanceTimersByTimeAsync(REST))
    expect(read(getThread)).toEqual(['th2'])
  })

  it('reads the task chosen in a list once it stays chosen, and not one chosen only on the way past', async () => {
    const { getThread, choose } = opened()
    choose('th3')
    await act(() => vi.advanceTimersByTimeAsync(REST / 2))
    choose('th4')
    await act(() => vi.advanceTimersByTimeAsync(REST))
    expect(read(getThread)).toEqual(['th4'])
  })
})
