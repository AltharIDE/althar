import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { AccountDoor, type AccountDoorProps } from '../../../src/screens/AccountDoor/AccountDoor'
import { CloudAccountPanel } from '../../../src/screens/AccountDoor/CloudAccountPanel'

const ways = () => ({ onLocal: vi.fn(), onSignIn: vi.fn(), onOpenPage: vi.fn(), onCancel: vi.fn(), onContinue: vi.fn() })
const door = (props: Partial<AccountDoorProps> & Pick<AccountDoorProps, 'step'>) => {
  const handlers = ways()
  render(<AccountDoor {...handlers} {...props} />)
  return handlers
}

describe('the door before the welcome', () => {
  it('offers the two ways in, each a press, and what an account brings beside them', () => {
    const { onLocal, onSignIn } = door({ step: { kind: 'door' } })
    expect(screen.getByRole('heading', { name: 'Welcome to Althar' })).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: /Use Althar on this Mac/ }))
    expect(onLocal).toHaveBeenCalledOnce()
    fireEvent.click(screen.getByRole('button', { name: /Sign in to Althar/ }))
    expect(onSignIn).toHaveBeenCalledOnce()
    const brings = within(screen.getByRole('list', { name: 'What an Althar account brings' }))
    expect(brings.getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      expect.stringContaining('This computer, from anywhere'),
      expect.stringContaining('Cloud workspaces'),
      expect.stringContaining('Cloud sandboxes'),
      expect.stringContaining('Teams and multiplayer'),
    ])
    // Staying here loses nothing: it says so where both ways meet.
    expect(screen.getByText('Your projects stay on this Mac either way.')).toBeTruthy()
  })

  it('holds the code’s place while the cloud is asked for one', () => {
    door({ step: { kind: 'starting' } })
    expect(screen.getByRole('heading', { name: 'Finish in your browser' })).toBeTruthy()
    expect(screen.getByText('Asking Althar Cloud for a code')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Copy' })).toBeNull()
  })

  it('shows the code a letter a cell, read out whole, with how long it works and the ways on', () => {
    const { onOpenPage, onCancel } = door({ step: { kind: 'code', code: 'KX4-27Q', left: '9:41' } })
    expect(screen.getByText('Code K X 4 2 7 Q')).toBeTruthy()
    expect(screen.getByText('9:41 left')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: /Open the page again/ }))
    expect(onOpenPage).toHaveBeenCalledOnce()
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(onCancel).toHaveBeenCalledOnce()
  })

  it('leaves a code for the door on Escape', () => {
    const { onCancel } = door({ step: { kind: 'code', code: 'KX4-27Q', left: '9:41' } })
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(onCancel).toHaveBeenCalledOnce()
  })

  it('asks for a new code once one runs out', () => {
    const { onSignIn } = door({ step: { kind: 'ranOut', code: 'KX4-27Q' } })
    expect(screen.getByRole('alert').textContent).toContain('That code ran out.')
    expect(screen.queryByRole('button', { name: 'Copy' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Get a new code' }))
    expect(onSignIn).toHaveBeenCalledOnce()
  })

  it.each([
    { step: { kind: 'stopped' as const }, says: 'The code didn’t match in your browser, so the sign-in stopped.' },
    { step: { kind: 'failed' as const, said: 'Althar couldn’t reach Althar Cloud.' }, says: 'Althar couldn’t reach Althar Cloud.' },
  ])('says why it stopped, with trying again or staying here: $step.kind', ({ step, says }) => {
    const { onSignIn, onLocal } = door({ step })
    expect(screen.getByText(says)).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(onSignIn).toHaveBeenCalledOnce()
    fireEvent.click(screen.getByRole('button', { name: 'Use Althar on this Mac instead' }))
    expect(onLocal).toHaveBeenCalledOnce()
  })

  it('greets the person by name once signed in, and goes on from Continue, which has the focus', () => {
    const { onContinue } = door({ step: { kind: 'signedIn', name: 'Mara Okafor', email: 'mara@kestrel.dev' } })
    expect(screen.getByRole('heading', { name: 'Welcome, Mara' })).toBeTruthy()
    expect(screen.getByText('Signed in as mara@kestrel.dev. Nothing on this Mac was uploaded.')).toBeTruthy()
    const go = screen.getByRole('button', { name: 'Continue' })
    expect(document.activeElement).toBe(go)
    fireEvent.click(go)
    expect(onContinue).toHaveBeenCalledOnce()
  })
})

describe('Settings › Your account', () => {
  const panel = (step: Parameters<typeof CloudAccountPanel>[0]['step']) => {
    const handlers = { onSignIn: vi.fn(), onOpenPage: vi.fn(), onCancel: vi.fn(), onSignOut: vi.fn() }
    render(<CloudAccountPanel step={step} {...handlers} />)
    return handlers
  }

  it('offers the sign-in, with what an account brings under it', () => {
    const { onSignIn } = panel({ kind: 'door' })
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }))
    expect(onSignIn).toHaveBeenCalledOnce()
    expect(screen.getByRole('heading', { name: 'What an account brings' })).toBeTruthy()
  })

  it('opens out into the code in place', () => {
    panel({ kind: 'code', code: 'KX4-27Q', left: '9:41' })
    expect(screen.getByText('Code K X 4 2 7 Q')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Sign in' })).toBeNull()
    expect(screen.queryByRole('heading', { name: 'What an account brings' })).toBeNull()
  })

  it('says who is signed in, with signing out at its end', () => {
    const { onSignOut } = panel({ kind: 'signedIn', name: 'Mara Okafor', email: 'mara@kestrel.dev' })
    expect(screen.getByText('Mara Okafor')).toBeTruthy()
    expect(screen.getByText('mara@kestrel.dev')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Sign out' }))
    expect(onSignOut).toHaveBeenCalledOnce()
  })
})
