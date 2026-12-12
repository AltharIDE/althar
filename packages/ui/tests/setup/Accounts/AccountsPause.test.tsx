import { render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { ACCOUNTS } from '../../../src/fixtures/setup/setup'
import { Accounts } from '../../../src/setup/Accounts/Accounts'

/*
 * An account the person paused (DEV-327): its line says Paused in place of what pays, and asks nobody to sign in to it; its
 * menu offers Resume where it offered Pause.
 */

describe('a paused account', () => {
  it('offers Pause, and Resume once it is paused, each saying what it does', async () => {
    const onPause = vi.fn()
    const { rerender } = render(<Accounts agent="Codex" accounts={ACCOUNTS} onPause={onPause} />)
    await userEvent.click(screen.getByRole('button', { name: 'More for Northwind' }))
    const pause = await screen.findByRole('menuitem', { name: 'Pause' })
    expect(pause).toHaveAccessibleDescription('No new work goes to it until you resume it')
    await userEvent.click(pause)
    expect(onPause).toHaveBeenCalledWith('acc_work', true)

    const paused = ACCOUNTS.map((account) => (account.id === 'acc_work' ? { ...account, paused: true } : account))
    rerender(<Accounts agent="Codex" accounts={paused} onPause={onPause} />)
    expect(screen.getByText('Paused')).toBeInTheDocument()
    // Its plan's word gives way to it; the others keep theirs.
    expect(screen.queryByText('ChatGPT Team')).not.toBeInTheDocument()
    expect(screen.getByText('ChatGPT Pro')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'More for Northwind' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Resume' }))
    expect(onPause).toHaveBeenLastCalledWith('acc_work', false)
  })

  it('is never asked to sign in, though it is signed out, and is offered no pause where nothing can pause', async () => {
    const paused = ACCOUNTS.map((account) => (account.id === 'acc_side' ? { ...account, paused: true } : account))
    render(<Accounts agent="Codex" accounts={paused} onSignIn={vi.fn()} />)
    // The one signed out and paused says Paused; no button asks for its sign-in.
    expect(screen.getByText('Paused')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Sign in' })).not.toBeInTheDocument()
    // Without a way to pause, the menu has none.
    await userEvent.click(screen.getByRole('button', { name: 'More for Northwind' }))
    expect(await screen.findByRole('menuitem', { name: 'Sign in again' })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'Pause' })).not.toBeInTheDocument()
  })
})
