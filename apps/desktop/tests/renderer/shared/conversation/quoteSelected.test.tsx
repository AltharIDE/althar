import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useRef } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { Dictation } from '@althar/ui/composer'
import { Markdown, Thread, Turn } from '@althar/ui/thread'

import { useBoard } from '../../../../src/renderer/features/board/useBoard'
import { useConnections } from '../../../../src/renderer/features/connections/useConnections'
import { ProjectView } from '../../../../src/renderer/features/project/ProjectView'
import { useProject } from '../../../../src/renderer/features/project/useProject'
import { TaskView } from '../../../../src/renderer/features/task/TaskView'
import { useTask } from '../../../../src/renderer/features/task/useTask'
import { draftOf } from '../../../../src/renderer/shared/composer/drafts'
import { QuoteSelected } from '../../../../src/renderer/shared/conversation/QuoteSelected'
import { coordinatorSnapshot, fakeClient, items, snapshot } from '../../../fixtures'
import { useSettingsOf, withServices } from '../../../render'

/*
 * Words an agent said, selected in a conversation, quoted into its composer
 * (shared/conversation/QuoteSelected, useComposer's `quote`): at once, ahead
 * of where the caret was, unsent and focused, a step Undo takes back whole;
 * in a task's conversation (an aside's and an artifact's chat are one) and
 * the coordinator's, which offers Ask in an aside beside it.
 */

function Task() {
  return <TaskView model={useTask('th1')} onBack={vi.fn()} />
}

function Project() {
  return (
    <ProjectView
      model={useProject('p1')}
      board={useBoard('p1')}
      connections={useConnections()}
      settings={useSettingsOf('p1')}
      onTask={vi.fn()}
    />
  )
}

/** Selects what an element holds, as the pointer does, and lets go. */
const select = (element: Element) => {
  const range = document.createRange()
  range.selectNodeContents(element)
  const selection = document.getSelection()
  selection?.removeAllRanges()
  selection?.addRange(range)
  fireEvent.mouseUp(element)
}

const field = (name: string) => screen.getByRole<HTMLTextAreaElement>('textbox', { name })
const undo = (name: string) => fireEvent.keyDown(field(name), { key: 'z', code: 'KeyZ', metaKey: true })

const TASK = 'Tell Claude Code something'

describe('quoting what an agent said into its conversation’s composer', () => {
  it('puts the words in the task’s composer at once, unsent, with the caret after them, and Undo takes them back whole', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => snapshot({ items: [items.you('Where?'), items.says('It retries in two places.')] })),
    })
    withServices(<Task />, client)
    select(await screen.findByText('It retries in two places.'))
    await userEvent.click(await screen.findByRole('button', { name: 'Quote' }))
    const quoted = '> It retries in two places.\n\n'
    expect(field(TASK)).toHaveProperty('value', quoted)
    await waitFor(() => expect(document.activeElement).toBe(field(TASK)))
    expect(field(TASK).selectionStart).toBe(quoted.length)
    expect(document.getSelection()?.isCollapsed).toBe(true)
    expect(client.send).not.toHaveBeenCalled()
    await userEvent.type(field(TASK), 'Why twice?')
    undo(TASK)
    expect(field(TASK)).toHaveProperty('value', quoted)
    undo(TASK)
    expect(field(TASK)).toHaveProperty('value', '')
  })

  it('quotes ahead of where the caret was as the person left the field, a blank line either side', async () => {
    const { client } = fakeClient({ getThread: vi.fn(async () => snapshot({ items: [items.says('It retries in two places.')] })) })
    withServices(<Task />, client)
    await userEvent.type(await screen.findByRole('textbox', { name: TASK }), 'Both are wrong. Keep one.')
    field(TASK).setSelectionRange(15, 15)
    fireEvent.blur(field(TASK))
    select(screen.getByText('It retries in two places.'))
    fireEvent.keyDown(document.body, { key: 'q', code: 'KeyQ' })
    const head = 'Both are wrong.\n\n> It retries in two places.\n\n'
    expect(field(TASK)).toHaveProperty('value', `${head}Keep one.`)
    await waitFor(() => expect(field(TASK).selectionStart).toBe(head.length))
  })

  it('takes several quotes into one draft, each its own, while the agent is still at work', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () =>
        snapshot({
          session: { ...snapshot().session!, turnRunning: true },
          items: [items.says('It retries in two places.'), items.says('The worker gives up after three.')],
        }),
      ),
    })
    withServices(<Task />, client)
    select(await screen.findByText('It retries in two places.'))
    await userEvent.click(await screen.findByRole('button', { name: 'Quote' }))
    // The composer takes the focus a frame later, as the person sees it; taking it moves jsdom's selection into the field,
    // so the next words are selected after it, as a person can only select them.
    await waitFor(() => expect(document.activeElement).toBeInstanceOf(HTMLTextAreaElement))
    select(screen.getByText('The worker gives up after three.'))
    await userEvent.click(await screen.findByRole('button', { name: 'Quote' }))
    expect(draftOf('thread:th1').text).toBe('> It retries in two places.\n\n> The worker gives up after three.\n\n')
  })

  it('offers Quote and Ask in an aside over the coordinator’s words, and quotes into its own composer', async () => {
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.you('Where?'), items.says('It retries in two places.')] })),
    })
    withServices(<Project />, client)
    select(await screen.findByText('It retries in two places.'))
    await screen.findByRole('button', { name: 'Ask in an aside' })
    await userEvent.click(screen.getByRole('button', { name: 'Quote' }))
    expect(field('Tell the coordinator something')).toHaveProperty('value', '> It retries in two places.\n\n')
    expect(screen.queryByRole('button', { name: 'Ask in an aside' })).toBeNull()
  })

  it('offers nothing over the person’s own words', async () => {
    const { client } = fakeClient({
      getThread: vi.fn(async () => snapshot({ items: [items.you('Where does it retry?'), items.says('Here.')] })),
    })
    withServices(<Task />, client)
    select(await screen.findByText('Where does it retry?'))
    await screen.findByText('Here.')
    expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull()
  })
})

describe('quoting while the composer is dictated into', () => {
  function Conversation({
    dictation,
    onAsk,
  }: {
    dictation: Pick<Dictation, 'elapsed' | 'busy'> | undefined
    onAsk?: (words: string) => void
  }) {
    const within = useRef<HTMLDivElement>(null)
    const quote = vi.fn()
    return (
      <div ref={within}>
        <Thread label="Conversation">
          <Turn voice="Claude Code">
            <Markdown source="It retries in two places." />
          </Turn>
        </Thread>
        <QuoteSelected within={within} composer={{ quote }} dictation={dictation} {...(onAsk === undefined ? {} : { onAsk })} />
      </div>
    )
  }

  it('offers no Quote while it listens or writes down what was said, and Ask in an aside all the same', async () => {
    const view = render(<Conversation dictation={{ elapsed: '0:04' }} onAsk={vi.fn()} />)
    select(screen.getByText('It retries in two places.'))
    await screen.findByRole('button', { name: 'Ask in an aside' })
    expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull()
    view.rerender(<Conversation dictation={{ elapsed: null, busy: true }} />)
    select(screen.getByText('It retries in two places.'))
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Ask in an aside' })).toBeNull())
    expect(screen.queryByRole('button', { name: 'Quote' })).toBeNull()
    view.rerender(<Conversation dictation={{ elapsed: null }} />)
    select(screen.getByText('It retries in two places.'))
    expect(await screen.findByRole('button', { name: 'Quote' })).toBeTruthy()
  })
})
