import { act, render } from '@testing-library/react'
import { Activity, StrictMode } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  sayToCoordinator,
  UNSHOWN,
  useCoordinatorShown,
  useCoordinatorWanted,
} from '../../../../src/renderer/shared/composer/openCoordinator'

/*
 * Words said to a project's coordinator from elsewhere (the workspace's ask, a chat
 * made a task): taken by its view, which says whether the coordinator took
 * them, or given back unsaid where no view of the project could take them,
 * and then never said later.
 */

/** A project's screen as it is shown: its conversation read or not, or not read for good. */
function Screen({
  projectId,
  read,
  failed = false,
  takes = true,
  onWords,
}: {
  projectId: string
  read: boolean
  failed?: boolean
  takes?: boolean
  onWords: (words: string | null) => void
}) {
  useCoordinatorShown(projectId, failed)
  useCoordinatorWanted(read ? projectId : null, (words) => {
    onWords(words)
    return Promise.resolve(takes)
  })
  return null
}

afterEach(() => {
  vi.useRealTimers()
})

describe('words said to a coordinator from elsewhere', () => {
  it('are taken by its project’s view once its conversation is read, and answered whether the coordinator took them', async () => {
    const heard = vi.fn()
    const { rerender } = render(<Screen projectId="p1" read={false} onWords={heard} />)
    const said = sayToCoordinator('p1', 'Make it a task.')
    expect(heard).not.toHaveBeenCalled()
    rerender(<Screen projectId="p1" read onWords={heard} />)
    expect(await said).toBe('taken')
    expect(heard).toHaveBeenCalledWith('Make it a task.')
  })

  it('are answered refused where the coordinator didn’t take them', async () => {
    render(<Screen projectId="p1" read takes={false} onWords={vi.fn()} />)
    expect(await sayToCoordinator('p1', 'Make it a task.')).toBe('refused')
  })

  it('are given back where the project’s screen is left before its conversation is read, and never said when it is shown again', async () => {
    const heard = vi.fn()
    const { unmount } = render(<Screen projectId="p1" read={false} onWords={heard} />)
    const said = sayToCoordinator('p1', 'Make it a task.')
    unmount()
    expect(await said).toBe('unclaimed')
    render(<Screen projectId="p1" read onWords={heard} />)
    await act(async () => {})
    expect(heard).not.toHaveBeenCalled()
  })

  it('are given back where the project’s kept screen is hidden, the person gone elsewhere, before it took them', async () => {
    const heard = vi.fn()
    const { rerender } = render(
      <Activity mode="visible">
        <Screen projectId="p1" read={false} onWords={heard} />
      </Activity>,
    )
    const said = sayToCoordinator('p1', 'Make it a task.')
    rerender(
      <Activity mode="hidden">
        <Screen projectId="p1" read={false} onWords={heard} />
      </Activity>,
    )
    expect(await said).toBe('unclaimed')
    rerender(
      <Activity mode="visible">
        <Screen projectId="p1" read onWords={heard} />
      </Activity>,
    )
    await act(async () => {})
    expect(heard).not.toHaveBeenCalled()
  })

  it('still wait where the project’s screen shows again at once, as its effects run again', async () => {
    const heard = vi.fn()
    const said = sayToCoordinator('p1', 'Make it a task.')
    // Under StrictMode its effects run twice as it is shown: left and shown again in the same moment.
    const { rerender } = render(
      <StrictMode>
        <Screen projectId="p1" read={false} onWords={heard} />
      </StrictMode>,
    )
    await act(async () => {
      await new Promise((settled) => setTimeout(settled, 0))
    })
    rerender(
      <StrictMode>
        <Screen projectId="p1" read onWords={heard} />
      </StrictMode>,
    )
    expect(await said).toBe('taken')
    expect(heard).toHaveBeenCalledWith('Make it a task.')
  })

  it('are given back where the project’s conversation couldn’t be read', async () => {
    const heard = vi.fn()
    const { rerender } = render(<Screen projectId="p1" read={false} onWords={heard} />)
    const said = sayToCoordinator('p1', 'Make it a task.')
    rerender(<Screen projectId="p1" read={false} failed onWords={heard} />)
    expect(await said).toBe('unclaimed')
  })

  it('wait for a screen of their project to be shown, and are given back where none is in time', async () => {
    vi.useFakeTimers()
    const heard = vi.fn()
    const answered = vi.fn()
    void sayToCoordinator('later', 'First.').then(answered)
    await act(async () => {
      vi.advanceTimersByTime(UNSHOWN - 1)
    })
    expect(answered).not.toHaveBeenCalled()
    await act(async () => {
      vi.advanceTimersByTime(1)
    })
    expect(answered).toHaveBeenCalledWith('unclaimed')
    // Shown in time, they wait for its conversation however long it takes to read.
    const { rerender } = render(<Screen projectId="later2" read={false} onWords={heard} />)
    const second = sayToCoordinator('later2', 'Second.')
    await act(async () => {
      vi.advanceTimersByTime(UNSHOWN * 2)
    })
    rerender(<Screen projectId="later2" read onWords={heard} />)
    vi.useRealTimers()
    expect(await second).toBe('taken')
    expect(heard).toHaveBeenCalledWith('Second.')
  })

  it('are given back unsaid where others are said before a view took them', async () => {
    const first = sayToCoordinator('p1', 'First.')
    const second = sayToCoordinator('p1', 'Second.')
    const heard = vi.fn()
    render(<Screen projectId="p1" read onWords={heard} />)
    expect(await first).toBe('unclaimed')
    expect(await second).toBe('taken')
    expect(heard).toHaveBeenCalledTimes(1)
    expect(heard).toHaveBeenCalledWith('Second.')
  })
})
