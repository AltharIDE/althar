import { act, fireEvent, render, screen } from '@testing-library/react'
import { useState } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { CheckoutWait } from '@althar/contracts'
import { ProjectInk as KitInk } from '@althar/ui/foundations'

import { chooseFace, chosenFaces, forgetChosenFaces } from '../../src/renderer/features/task/chosenFaces'
import { forgetHiddenUpdates, hideUpdate, useHiddenUpdates } from '../../src/renderer/features/updates/hidden'
import { revealSearch, useSearchReveal } from '../../src/renderer/features/finder/revealSearch'
import { contractInk, kitInk } from '../../src/renderer/shared/words/inks'
import { localText } from '../../src/renderer/shared/tasks/local'
import { linkedWords } from '../../src/renderer/shared/thread/noteLinks'
import { StandInPlace, standInText } from '../../src/renderer/shared/tasks/StandInPlace'

const taken: CheckoutWait = { why: 'taken', by: { taskId: 'task_1', title: 'Pairing' } }
const committed: CheckoutWait = { why: 'changes', repository: 'althar' }

describe('words and marks the window keeps for itself', () => {
  afterEach(() => {
    forgetChosenFaces()
    forgetHiddenUpdates()
    revealSearch('', '')
  })

  it('says what Local is waiting for, and maps an ink both ways, clay where it knows none', () => {
    expect(localText.after(taken)).toBe('After Pairing')
    expect(localText.waits(taken)).toBe('Waits for Local: Pairing is there')
    expect(localText.after(committed)).toContain('althar’s changes are committed')
    expect(localText.waits(committed)).toContain('althar’s changes are committed')
    // Waiting, as answered, for a step of git's under way there, or for files git doesn't track that the branch would overwrite.
    expect(localText.waits({ ...committed, midway: 'rebase' })).toBe('Waits until althar’s rebase is finished')
    expect(localText.after({ ...committed, midway: 'am' })).toBe('Once althar’s git am is finished')
    expect(localText.waits({ ...committed, midway: 'unknown' })).toBe('Waits until althar’s step of git’s is finished')
    expect(localText.waits({ ...committed, overwrites: ['README.md'] })).toBe(
      'Waits until althar’s untracked README.md is moved or removed',
    )
    expect(localText.after({ ...committed, overwrites: ['a.md', 'docs/'] })).toBe('Once 2 of althar’s untracked files are moved or removed')
    expect(localText.inCheckoutAt('/src')).toBe('Works in your checkout, /src')
    expect(kitInk('slate')).toBe(KitInk.Slate)
    expect(contractInk(KitInk.Slate)).toBe('slate')
    expect(kitInk('no-such-ink' as 'slate')).toBe(KitInk.Clay)
    expect(contractInk('no-such-ink' as KitInk)).toBe('clay')
  })

  it('keeps the latest face for each task, and forgets the oldest past two hundred', () => {
    for (let index = 0; index < 201; index++) chooseFace(`task-${index}`, index % 2 === 0 ? 'talk' : 'out')
    expect(chosenFaces.size).toBe(200)
    expect(chosenFaces.has('task-0')).toBe(false)
    chooseFace('task-1', 'graph')
    expect(chosenFaces.get('task-1')).toBe('graph')
    expect(chosenFaces.size).toBe(200)
    forgetChosenFaces()
    expect(chosenFaces.size).toBe(0)
  })

  it('puts an update aside until a newer one, even where it cannot be kept', () => {
    function Probe() {
      const hidden = useHiddenUpdates()
      return <span>{hidden.app ?? 'none'}</span>
    }
    render(<Probe />)
    act(() => hideUpdate('app', '1.2.0'))
    act(() => hideUpdate('workers', '0.3.0'))
    expect(screen.getByText('1.2.0')).toBeTruthy()
    const setItem = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('full')
    })
    hideUpdate('workspace', '0.4.0')
    setItem.mockRestore()
    const removeItem = vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    expect(() => forgetHiddenUpdates()).not.toThrow()
    removeItem.mockRestore()
  })

  it('reveals a search result only in the thread it was meant for', () => {
    const show = vi.fn()
    function Probe({ threadId }: { threadId?: string }) {
      const [seen, setSeen] = useState('')
      useSearchReveal(threadId, (itemId) => {
        show(itemId)
        setSeen(itemId)
      })
      return <span>{seen}</span>
    }
    const view = render(<Probe threadId="other" />)
    act(() => revealSearch('thread-1', 'item-9'))
    expect(show).not.toHaveBeenCalled()
    view.rerender(<Probe threadId="thread-1" />)
    expect(show).toHaveBeenCalledWith('item-9')
    show.mockClear()
    act(() => revealSearch('thread-1', 'item-2'))
    expect(show).toHaveBeenCalledWith('item-2')
  })

  it('says why a lead is standing in, and links the words a note names', () => {
    expect(standInText.why('Sol', '', 'stall')).toContain('ended its step without a report')
    expect(standInText.why('Sol', '', 'low')).toContain('was nearly out of usage')
    expect(standInText.why('Sol', '', 'limit')).toContain('ran out of usage')
    expect(standInText.why('Sol', '16:00')).toContain('at 16:00')
    const putBack = vi.fn()
    render(<StandInPlace given="Sol" until={null} why="stall" onPutBack={putBack} />)
    fireEvent.click(screen.getByRole('button', { name: 'For Sol' }))
    expect(putBack).toHaveBeenCalledOnce()

    const view = render(<p>{linkedWords('See the test, then test / linux', undefined)}</p>)
    expect(view.container.textContent).toBe('See the test, then test / linux')
    view.rerender(<p>{linkedWords('See the test, then test / linux', [])}</p>)
    view.rerender(
      <p>
        {linkedWords('See the test, then test / linux', [
          { label: 'See', url: 'https://example.test/see' },
          { label: 'missing', url: 'https://example.test/no' },
          { label: 'test', url: 'https://example.test/late', at: 19 },
        ])}
      </p>,
    )
    const links = view.container.querySelectorAll('a')
    expect(links).toHaveLength(2)
    expect(links[0]?.getAttribute('href')).toBe('https://example.test/see')
    expect(links[1]?.textContent).toBe('test')
  })
})
