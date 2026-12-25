import { render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { expect, it, vi } from 'vitest'

import { Dialog } from '../../../src/primitives/Dialog/Dialog'

it('closes an ordinary dialog on Escape', async () => {
  const close = vi.fn()
  render(
    <Dialog title="Settings" onClose={close}>
      <input aria-label="Name" />
    </Dialog>,
  )
  const user = userEvent.setup()
  await user.click(screen.getByLabelText('Name'))
  await user.keyboard('{Escape}')
  expect(close).toHaveBeenCalledOnce()
})

it('takes a dialog’s step back before closing it', async () => {
  const close = vi.fn()
  const back = vi.fn()
  render(
    <Dialog title="Settings" onClose={close} onBack={back}>
      <input aria-label="Name" />
    </Dialog>,
  )
  const user = userEvent.setup()
  await user.click(screen.getByLabelText('Name'))
  await user.keyboard('{Escape}')
  expect(back).toHaveBeenCalledOnce()
  expect(close).not.toHaveBeenCalled()
})

it('lets an editing module consume Escape before the dialog steps back or closes', async () => {
  const close = vi.fn()
  const back = vi.fn()
  const cancel = vi.fn((event: KeyboardEvent) => event.preventDefault())
  render(
    <Dialog title="Settings" onClose={close} onBack={back} onEscapeKeyDown={cancel}>
      <input aria-label="Name" />
    </Dialog>,
  )
  const user = userEvent.setup()
  await user.click(screen.getByLabelText('Name'))
  await user.keyboard('{Escape}')
  expect(cancel).toHaveBeenCalledOnce()
  expect(back).not.toHaveBeenCalled()
  expect(close).not.toHaveBeenCalled()
})

it('goes as it unmounts, a still, hidden picture of it fading where it was', async () => {
  const frames: Keyframe[][] = []
  const animate = vi.fn((keyframes: Keyframe[]) => {
    frames.push(keyframes)
    return { finished: new Promise(() => {}) } as unknown as Animation
  })
  Object.defineProperty(HTMLElement.prototype, 'animate', { value: animate, configurable: true, writable: true })
  try {
    const view = render(<Dialog title="Settings" onClose={vi.fn()} />)
    await screen.findByRole('dialog', { name: 'Settings' })
    view.unmount()
    await new Promise<void>((done) => queueMicrotask(done))
    expect(screen.queryByRole('dialog')).toBeNull()
    const left = [...document.body.querySelectorAll<HTMLElement>('[aria-hidden="true"]')].filter((one) => one.inert)
    expect(left).toHaveLength(2)
    expect(left[1]?.textContent).toContain('Settings')
    expect(frames[0]).toEqual([{ opacity: '1' }, { opacity: 0 }])
    expect(frames[1]?.at(-1)).toMatchObject({ opacity: 0, transform: 'translateX(-50%) scale(0.96)' })
  } finally {
    Reflect.deleteProperty(HTMLElement.prototype, 'animate')
    document.body.replaceChildren()
  }
})

it('goes at once where another dialog opens in its place, and fades from over one that stays', async () => {
  const animate = vi.fn(() => ({ finished: new Promise(() => {}) }) as unknown as Animation)
  Object.defineProperty(HTMLElement.prototype, 'animate', { value: animate, configurable: true, writable: true })
  const left = () => [...document.body.querySelectorAll<HTMLElement>('[aria-hidden="true"]')].filter((one) => one.inert)
  try {
    const view = render(<Dialog title="Workspaces" onClose={vi.fn()} />)
    await screen.findByRole('dialog', { name: 'Workspaces' })
    view.rerender(<Dialog key="next" title="Connect a workspace" onClose={vi.fn()} />)
    await screen.findByRole('dialog', { name: 'Connect a workspace' })
    await new Promise<void>((done) => queueMicrotask(done))
    expect(left()).toHaveLength(0)

    view.rerender(
      <>
        <Dialog key="next" title="Connect a workspace" onClose={vi.fn()} />
        <Dialog key="over" title="Sure?" onClose={vi.fn()} />
      </>,
    )
    await screen.findByRole('dialog', { name: 'Sure?' })
    view.rerender(<Dialog key="next" title="Connect a workspace" onClose={vi.fn()} />)
    await new Promise<void>((done) => queueMicrotask(done))
    expect(left().map((one) => one.textContent)).toContain('Sure?')
    view.unmount()
    await new Promise<void>((done) => queueMicrotask(done))
  } finally {
    Reflect.deleteProperty(HTMLElement.prototype, 'animate')
    document.body.replaceChildren()
  }
})
