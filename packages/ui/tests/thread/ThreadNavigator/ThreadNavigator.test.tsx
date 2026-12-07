import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { Fragment } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { Delivery } from '../../../src/foundations/vocabulary'
import { TaskFace } from '../../../src/thread/TaskFace/TaskFace'
import { Thread } from '../../../src/thread/Thread/Thread'
import { Prose, Turn } from '../../../src/thread/Turn/Turn'
import { You } from '../../../src/thread/You/You'

beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockReturnValue(1500)
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(400)
})
afterEach(() => vi.restoreAllMocks())

function Conversation({ reply = 'First answer', earlier = false }: { reply?: string; earlier?: boolean }) {
  return (
    <TaskFace composer={<input aria-label="Message" />}>
      <Thread label="Chat">
        <div hidden={!earlier}>
          <You>Earlier question</You>
          <Turn voice="Agent">
            <Prose>Earlier answer</Prose>
          </Turn>
        </div>
        <You>First question</You>
        <Turn voice="Agent">
          <Prose>{reply}</Prose>
        </Turn>
        <You>Second question</You>
        <Turn voice="Agent">
          <Prose>Second answer</Prose>
        </Turn>
        <You delivery={Delivery.Queued}>Waiting to send</You>
      </Thread>
    </TaskFace>
  )
}

function Long({ count }: { count: number }) {
  return (
    <TaskFace composer={null}>
      <Thread label="Chat">
        {Array.from({ length: count }, (_, i) => (
          <Fragment key={i}>
            <You>{`Question ${i + 1}`}</You>
            <Turn voice="Agent">
              <Prose>{`Answer ${i + 1}`}</Prose>
            </Turn>
          </Fragment>
        ))}
      </Thread>
    </TaskFace>
  )
}

const navigation = () => screen.findByRole('navigation', { name: 'Conversation navigation' })

describe('conversation navigation', () => {
  it('previews a message and its answer on keyboard focus and dismisses on Escape', async () => {
    render(<Conversation />)
    const nav = await navigation()
    expect(within(nav).getAllByRole('button')).toHaveLength(2)
    const first = within(nav).getByRole('button', { name: 'Go to message 1: First question' })
    act(() => first.focus())
    fireEvent.keyDown(first, { key: 'End' })
    expect(within(nav).getAllByRole('button').at(-1)).toHaveFocus()
    fireEvent.keyDown(document.activeElement ?? first, { key: 'Home' })
    expect(first).toHaveFocus()
    const preview = await screen.findByRole('tooltip')
    expect(preview).toHaveTextContent('First question')
    expect(preview).toHaveTextContent('First answer')
    expect(preview).not.toHaveTextContent('Second answer')
    fireEvent.keyDown(first, { key: 'Escape' })
    await waitFor(() => expect(screen.queryByRole('tooltip')).not.toBeInTheDocument())
  })

  it('updates streaming previews and indexes earlier messages only when opened', async () => {
    const { rerender } = render(<Conversation />)
    await navigation()
    act(() => screen.getByRole('button', { name: 'Go to message 1: First question' }).focus())
    rerender(<Conversation reply="The completed answer" earlier />)
    await waitFor(() => expect(within(screen.getByRole('navigation')).getAllByRole('button')).toHaveLength(3))
    const first = screen.getByRole('button', { name: 'Go to message 2: First question' })
    expect(first).toHaveFocus()
    expect(await screen.findByRole('tooltip')).toHaveTextContent('The completed answer')
    rerender(<Conversation reply="Another update" />)
    await waitFor(() => expect(within(screen.getByRole('navigation')).getAllByRole('button')).toHaveLength(2))
    expect(screen.queryByRole('button', { name: /Earlier question/ })).not.toBeInTheDocument()
  })

  it('jumps within its own scroller and follows which message is being read', async () => {
    const { container } = render(<Conversation />)
    const nav = await navigation()
    const first = within(nav).getByRole('button', { name: /message 1:/ })
    const second = within(nav).getByRole('button', { name: /message 2:/ })
    const prompt = screen.getByText('Second question').closest('article')
    const scroller = container.querySelector('[data-floats-host] > div > div')
    if (!(scroller instanceof HTMLElement) || !prompt) throw new Error('Conversation not mounted')
    scroller.scrollTop = 0
    vi.spyOn(prompt, 'getBoundingClientRect').mockImplementation(() => ({ top: 600 - scroller.scrollTop }) as DOMRect)
    fireEvent.scroll(scroller)
    expect(first).toHaveAttribute('aria-current', 'location')
    fireEvent.click(second)
    expect(scroller.scrollTop).toBe(570)
    fireEvent.scroll(scroller)
    expect(second).toHaveAttribute('aria-current', 'location')
    fireEvent.scroll(scroller, { target: { scrollTop: 0 } })
    expect(first).toHaveAttribute('aria-current', 'location')
  })

  it('readies the previews of the messages its view can reach, and of one the keys come to from afar', async () => {
    render(<Long count={100} />)
    const nav = await navigation()
    const stops = within(nav).getAllByRole('button')
    expect(stops).toHaveLength(100)
    // A preview's trigger says whether it is open; a stop with none ready says nothing.
    await waitFor(() => expect(stops[10]).toHaveAttribute('data-state', 'closed'))
    expect(stops[60]).not.toHaveAttribute('data-state')
    expect(stops[99]).toHaveAttribute('data-state', 'closed')
    // The keys come to a stop out of reach: it keeps the focus, and shows its preview as any stop does.
    act(() => stops[80]?.focus())
    const far = within(nav).getByRole('button', { name: 'Go to message 81: Question 81' })
    expect(far).toHaveFocus()
    expect(await screen.findByRole('tooltip')).toHaveTextContent('Answer 81')
    // Scrolled to, the stops in view are ready.
    fireEvent.scroll(nav, { target: { scrollTop: 900 } })
    expect(within(nav).getByRole('button', { name: 'Go to message 61: Question 61' })).toHaveAttribute('data-state', 'closed')
  })

  it('takes the person to a message whose stop they pressed out of reach, drawing the stop as it was until the press is over', async () => {
    const { container } = render(<Long count={100} />)
    const nav = await navigation()
    const scroller = container.querySelector('[data-floats-host] > div > div')
    const prompt = screen.getByText('Question 61').closest('article')
    if (!(scroller instanceof HTMLElement) || !prompt) throw new Error('Conversation not mounted')
    scroller.scrollTop = 0
    vi.spyOn(prompt, 'getBoundingClientRect').mockImplementation(() => ({ top: 6000 - scroller.scrollTop }) as DOMRect)
    const pressed = within(nav).getByRole('button', { name: 'Go to message 61: Question 61' })
    expect(pressed).not.toHaveAttribute('data-state')
    // Pressed, it takes the focus, as a button does, and the view scrolls to it: both would ready its preview.
    fireEvent.pointerDown(pressed)
    act(() => pressed.focus())
    fireEvent.scroll(nav, { target: { scrollTop: 900 } })
    // Released, the click lands on the tick the press began on: still there, as it was.
    expect(within(nav).getByRole('button', { name: 'Go to message 61: Question 61' })).toBe(pressed)
    fireEvent.pointerUp(pressed)
    fireEvent.click(pressed)
    expect(scroller.scrollTop).toBe(5970)
    // Then its preview is ready, and the focus stays on it: it shows, as on any stop focused.
    await waitFor(() => expect(within(nav).getByRole('button', { name: 'Go to message 61: Question 61' })).toHaveAttribute('data-state'))
    expect(within(nav).getByRole('button', { name: 'Go to message 61: Question 61' })).toHaveFocus()
    expect(await screen.findByRole('tooltip')).toHaveTextContent('Answer 61')
  })

  it('leaves short conversations and empty chats clear', async () => {
    vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockReturnValue(300)
    const { rerender } = render(<Conversation />)
    await act(async () => {
      await new Promise(requestAnimationFrame)
    })
    expect(screen.queryByRole('navigation')).not.toBeInTheDocument()
    rerender(
      <TaskFace composer={null}>
        <Thread label="Empty">{null}</Thread>
      </TaskFace>,
    )
    await act(async () => {
      await new Promise(requestAnimationFrame)
    })
    expect(screen.queryByRole('navigation')).not.toBeInTheDocument()
  })
})
