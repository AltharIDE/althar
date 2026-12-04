import { render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { ACCOUNTS } from '../../../src/fixtures/setup/setup'
import { Accounts } from '../../../src/setup/Accounts/Accounts'

/*
 * The agent's usual folder's account, whose sign-in the agent's own command reads too: signed out, and it stays, or signed
 * in again as someone else, each saying the agent's own command follows; or removed, Althar no longer using it, saying its
 * sign-in stays the agent's own. One just removed stands in its place a moment, with Undo.
 */

describe('the usual folder’s account', () => {
  it('is signed out, signed in again or removed from its menu, each saying what becomes of the agent’s own', async () => {
    const onSignOut = vi.fn()
    const onSignIn = vi.fn()
    const onRemove = vi.fn()
    render(<Accounts agent="Codex" accounts={ACCOUNTS} onSignIn={onSignIn} onRemove={onRemove} onSignOut={onSignOut} />)
    await userEvent.click(screen.getByRole('button', { name: 'More for Personal' }))
    expect(await screen.findByRole('menuitem', { name: 'Sign in again' })).toHaveAccessibleDescription("Codex's own command switches too")
    expect(screen.getByRole('menuitem', { name: 'Remove' })).toHaveAccessibleDescription("Codex's own sign-in stays")
    const signOut = screen.getByRole('menuitem', { name: 'Sign out' })
    expect(signOut).toHaveAccessibleDescription("Signs out Codex's own command too")
    await userEvent.click(signOut)
    expect(onSignOut).toHaveBeenCalledWith('acc_usual')
  })

  it('leaves any other account to be removed, as before', async () => {
    render(<Accounts agent="Codex" accounts={ACCOUNTS} onSignIn={vi.fn()} onRemove={vi.fn()} onSignOut={vi.fn()} />)
    await userEvent.click(screen.getByRole('button', { name: 'More for Northwind' }))
    expect(await screen.findByRole('menuitem', { name: /Remove/ })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'Sign out' })).not.toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: 'Sign in again' })).not.toHaveAccessibleDescription()
  })

  it('offers no sign-out where the agent has no command that signs out, nor once it is signed out', async () => {
    const { rerender } = render(<Accounts agent="Codex" accounts={ACCOUNTS} onSignIn={vi.fn()} onRemove={vi.fn()} />)
    await userEvent.click(screen.getByRole('button', { name: 'More for Personal' }))
    expect(await screen.findByRole('menuitem', { name: 'Sign in again' })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'Sign out' })).not.toBeInTheDocument()
    await userEvent.keyboard('{Escape}')
    const signedOut = ACCOUNTS.map((account) =>
      account.id === 'acc_usual' ? { ...account, state: { kind: 'signedOut' as const } } : account,
    )
    // Signed out, its line signs it in, and its menu only removes it.
    rerender(<Accounts agent="Codex" accounts={signedOut} onSignIn={vi.fn()} onSignOut={vi.fn()} />)
    expect(screen.getAllByRole('button', { name: 'Sign in' })).toHaveLength(2)
    expect(screen.queryByRole('button', { name: 'More for Personal' })).not.toBeInTheDocument()
    rerender(<Accounts agent="Codex" accounts={signedOut} onSignIn={vi.fn()} onRemove={vi.fn()} onSignOut={vi.fn()} />)
    await userEvent.click(screen.getByRole('button', { name: 'More for Personal' }))
    expect(await screen.findByRole('menuitem', { name: 'Remove' })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'Sign out' })).not.toBeInTheDocument()
  })
})

describe('an account just removed', () => {
  it('stands in its place a moment, with Undo, and keeps the list over the empty state while it is the last', async () => {
    const onUndo = vi.fn()
    const rest = ACCOUNTS.filter((account) => account.id !== 'acc_work')
    const { rerender } = render(<Accounts agent="Codex" accounts={rest} removed={{ name: 'Northwind', at: 1, onUndo }} />)
    const items = screen.getAllByRole('listitem')
    expect(items[1]).toHaveTextContent('Removed Northwind')
    await userEvent.click(screen.getByRole('button', { name: 'Undo' }))
    expect(onUndo).toHaveBeenCalled()
    // Where it stood past the end of a shorter list, it goes last.
    rerender(<Accounts agent="Codex" accounts={rest.slice(0, 1)} removed={{ name: 'Northwind', at: 5, onUndo }} />)
    expect(screen.getAllByRole('listitem').at(-1)).toHaveTextContent('Removed Northwind')
    rerender(<Accounts agent="OpenCode" accounts={[]} removed={{ name: 'main', at: 0, onUndo }} />)
    expect(screen.getByText('Removed main')).toBeVisible()
    expect(screen.queryByText('No accounts yet')).not.toBeInTheDocument()
    rerender(<Accounts agent="OpenCode" accounts={[]} />)
    expect(screen.getByText('No accounts yet')).toBeVisible()
  })
})
