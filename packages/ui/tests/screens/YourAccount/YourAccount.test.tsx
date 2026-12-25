import { fireEvent, render, screen, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { AccountCard } from '../../../src/screens/YourAccount/AccountCard'
import { DeleteAccount, DeleteAccountDialog, DeletionBanner } from '../../../src/screens/YourAccount/DeleteAccount'
import { handleProblem, nameProblem, ProfileHead } from '../../../src/screens/YourAccount/ProfileHead'
import { SignedInPlaces } from '../../../src/screens/YourAccount/SignedInPlaces'
import { SignInHero } from '../../../src/screens/YourAccount/SignInHero'
import { SignInWays } from '../../../src/screens/YourAccount/SignInWays'

const MARA = { name: 'Mara Okafor', handle: 'mara' }

const head = (problems = {}) => {
  const ways = { onName: vi.fn(), onHandle: vi.fn(), onChoosePicture: vi.fn(), onRemovePicture: vi.fn() }
  render(<ProfileHead person={MARA} problems={problems} {...ways} />)
  return ways
}

describe('the profile at the head of the account', () => {
  it('keeps the name as it is left or Enter is pressed, and puts it back on Escape', async () => {
    const { onName } = head()
    const name = screen.getByRole('textbox', { name: 'Name' })
    await userEvent.clear(name)
    await userEvent.type(name, 'Mara O.{Escape}')
    expect(name).toHaveProperty('value', 'Mara Okafor')
    expect(onName).not.toHaveBeenCalled()
    await userEvent.clear(name)
    await userEvent.type(name, '  Mara O.  {Enter}')
    // Enter leaves the field, and it is kept once.
    expect(onName).toHaveBeenCalledOnce()
    expect(onName).toHaveBeenCalledWith('Mara O.')
    expect(document.activeElement).not.toBe(name)
  })

  it('leaves the name being typed as it is where the account’s changes under it', async () => {
    const ways = { onName: vi.fn(), onHandle: vi.fn(), onChoosePicture: vi.fn(), onRemovePicture: vi.fn() }
    const profile = (name: string) => <ProfileHead person={{ ...MARA, name }} problems={{}} {...ways} />
    const { rerender } = render(profile('Mara Okafor'))
    const name = screen.getByRole('textbox', { name: 'Name' })
    await userEvent.type(name, ' Jr')
    rerender(profile('Maria Okafor'))
    expect(name).toHaveProperty('value', 'Mara Okafor Jr')
    await userEvent.keyboard('{Enter}')
    expect(ways.onName).toHaveBeenCalledWith('Mara Okafor Jr')
    // Changed while nothing is typed, the field shows it.
    rerender(profile('Mara O.'))
    expect(name).toHaveProperty('value', 'Mara O.')
  })

  it('takes a handle in lowercase, without its @, and says under it what can’t be one, never keeping it', async () => {
    const { onHandle } = head()
    const handle = screen.getByRole('textbox', { name: 'Handle' })
    await userEvent.clear(handle)
    await userEvent.type(handle, '@Mara--O')
    expect(handle).toHaveProperty('value', 'mara--o')
    expect(screen.getByText(/single hyphens between them/)).toBeTruthy()
    fireEvent.blur(handle)
    expect(onHandle).not.toHaveBeenCalled()
    await userEvent.clear(handle)
    await userEvent.type(handle, 'mara-o{Enter}')
    expect(onHandle).toHaveBeenCalledOnce()
    expect(onHandle).toHaveBeenCalledWith('mara-o')
  })

  it('says what the cloud refused under its field until it is typed again', async () => {
    head({ handle: '@admin is taken.', picture: 'That picture is too large.' })
    expect(screen.getByText('@admin is taken.')).toBeTruthy()
    expect(screen.getByText('That picture is too large.')).toBeTruthy()
    await userEvent.type(screen.getByRole('textbox', { name: 'Handle' }), 'x')
    expect(screen.queryByText('@admin is taken.')).toBeNull()
  })

  it('changes the picture by pressing it, or by dropping one on it', async () => {
    const { onChoosePicture } = head()
    const file = new File(['png'], 'me.png', { type: 'image/png' })
    const press = screen.getByRole('button', { name: 'Add a picture' })
    fireEvent.drop(press, { dataTransfer: { files: [file] } })
    expect(onChoosePicture).toHaveBeenCalledWith(file)
    const input = document.querySelector('input[type="file"]') as HTMLInputElement
    expect(input.accept).toBe('image/png,image/jpeg,image/webp')
    await userEvent.upload(input, file)
    expect(onChoosePicture).toHaveBeenCalledTimes(2)
  })

  it('reads names and handles as the cloud takes them', () => {
    expect(nameProblem('   ')).toBe('Your name can’t be empty.')
    expect(nameProblem('Mara\nOkafor')).toBe('Your name can’t be empty.')
    expect(nameProblem('x'.repeat(201))).toBe('A name is at most 200 characters.')
    expect(nameProblem(' Mara ')).toBeNull()
    expect(handleProblem('mara-okafor-2')).toBeNull()
    for (const wrong of ['-mara', 'mara-', 'ma--ra', 'Mara', 'ma ra', 'x'.repeat(40), '']) expect(handleProblem(wrong)).not.toBeNull()
  })
})

describe('the ways in and where they’re signed in', () => {
  it('lists each way, the email’s with no way to remove it, and removes the rest from their menus', async () => {
    const onRemove = vi.fn()
    const onAddPasskey = vi.fn()
    render(
      <SignInWays
        ways={[
          { id: 'cred_1', kind: 'passkey', title: 'iCloud Keychain', note: 'Added 2 December' },
          { id: 'email', kind: 'email', title: 'A code by email', note: 'mara@kestrel.dev' },
          { id: 'github', kind: 'github', title: 'GitHub', note: 'Linked 2 December' },
        ]}
        onRemove={onRemove}
        onAddPasskey={onAddPasskey}
      />,
    )
    expect(screen.queryByRole('button', { name: 'More for A code by email' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'More for GitHub' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Unlink' }))
    expect(onRemove).toHaveBeenCalledWith(expect.objectContaining({ id: 'github' }))
    await userEvent.click(screen.getByRole('button', { name: 'Add a passkey' }))
    expect(onAddPasskey).toHaveBeenCalledOnce()
  })

  it('says why a list couldn’t be read, with Try again, and holds its place while it is', async () => {
    const onRetry = vi.fn()
    const { rerender } = render(<SignInWays ways={undefined} onRemove={vi.fn()} onAddPasskey={vi.fn()} />)
    expect(document.querySelector('[aria-busy="true"]')).toBeTruthy()
    rerender(
      <SignInWays
        ways={undefined}
        failed="Althar couldn’t reach Althar Cloud."
        onRetry={onRetry}
        onRemove={vi.fn()}
        onAddPasskey={vi.fn()}
      />,
    )
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(onRetry).toHaveBeenCalledOnce()
  })

  it('signs this computer out at its row’s end, and another place from its menu', async () => {
    const onSignOutHere = vi.fn()
    const onSignOut = vi.fn()
    render(
      <SignedInPlaces
        places={[
          { id: 'ses_1', kind: 'here', title: 'Mara’s MacBook Pro', note: 'This Mac · Signed in 2 December' },
          { id: 'ses_3', kind: 'browser', title: 'In a browser', note: 'Last seen 2h ago' },
        ]}
        onSignOutHere={onSignOutHere}
        onSignOut={onSignOut}
      />,
    )
    await userEvent.click(screen.getByRole('button', { name: 'Sign out' }))
    expect(onSignOutHere).toHaveBeenCalledOnce()
    await userEvent.click(screen.getByRole('button', { name: 'More for In a browser' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Sign out there' }))
    expect(onSignOut).toHaveBeenCalledWith(expect.objectContaining({ id: 'ses_3' }))
  })

  it('offers signing this computer out while the list is read, and where it couldn’t be', async () => {
    const onSignOutHere = vi.fn()
    const { rerender } = render(<SignedInPlaces places={undefined} onSignOutHere={onSignOutHere} onSignOut={vi.fn()} />)
    expect(document.querySelector('[aria-busy="true"]')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Sign out' }))
    rerender(
      <SignedInPlaces
        places={undefined}
        failed="Althar couldn’t reach Althar Cloud."
        onRetry={vi.fn()}
        onSignOutHere={onSignOutHere}
        onSignOut={vi.fn()}
      />,
    )
    expect(screen.getByText('Althar couldn’t reach Althar Cloud.')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Sign out' }))
    expect(onSignOutHere).toHaveBeenCalledTimes(2)
  })
})

describe('deleting the account', () => {
  const dialog = (stage: 'ask' | 'busy' | 'confirm' | 'confirming' | 'signIn', problem?: string) => {
    const ways = { onDelete: vi.fn(), onOpenPage: vi.fn(), onClose: vi.fn() }
    render(<DeleteAccountDialog stage={stage} handle="mara" on="5 January 2027" problem={problem} signIn={<p>The code</p>} {...ways} />)
    return ways
  }

  it('asks once, with what goes and what stays', async () => {
    const { onDelete } = dialog('ask')
    const asked = screen.getByRole('dialog', { name: 'Delete your Althar account?' })
    expect(within(asked).getByText(/It’s deleted on 5 January 2027/)).toBeTruthy()
    expect(within(asked).getByText(/@mara/)).toBeTruthy()
    expect(within(asked).getByText(/Your projects on this Mac/)).toBeTruthy()
    await userEvent.click(within(asked).getByRole('button', { name: 'Delete account' }))
    expect(onDelete).toHaveBeenCalledOnce()
  })

  it('waits on a passkey in the browser, with its page to open again, and says what the cloud said', async () => {
    const { onOpenPage, onDelete } = dialog('confirm', 'Confirm it’s you with your passkey first.')
    const asked = screen.getByRole('dialog', { name: 'Confirm it’s you' })
    expect(within(asked).getByText('Confirm it’s you with your passkey first.')).toBeTruthy()
    await userEvent.click(within(asked).getByRole('button', { name: 'Open the page again' }))
    expect(onOpenPage).toHaveBeenCalledOnce()
    await userEvent.click(within(asked).getByRole('button', { name: 'I’ve confirmed it' }))
    expect(onDelete).toHaveBeenCalledOnce()
  })

  it('with no passkey, signs in again in place', () => {
    dialog('signIn')
    const asked = screen.getByRole('dialog', { name: 'Sign in again to delete it' })
    expect(within(asked).getByText('The code')).toBeTruthy()
    expect(within(asked).queryByRole('button', { name: 'Delete account' })).toBeNull()
  })

  it('says under it why what was asked wasn’t done', () => {
    render(<DeleteAccount onDelete={vi.fn()} notice={<p>You signed in to another Althar account, so nothing was changed.</p>} />)
    expect(screen.getByText('You signed in to another Althar account, so nothing was changed.')).toBeTruthy()
  })

  it('says when across Settings, with Cancel deletion', async () => {
    const onCancel = vi.fn()
    render(<DeletionBanner on="5 January" onCancel={onCancel} />)
    expect(screen.getByRole('status').textContent).toContain('Your account will be deleted on 5 January.')
    await userEvent.click(screen.getByRole('button', { name: 'Cancel deletion' }))
    expect(onCancel).toHaveBeenCalledOnce()
  })
})

describe('the card on top of Settings, and the page signed out', () => {
  it('says who, or offers signing in, and has a dot where something waits on the person', async () => {
    const onOpen = vi.fn()
    const { rerender } = render(<AccountCard person={{ name: 'Mara Okafor' }} line="@mara" current={false} onOpen={onOpen} />)
    expect(screen.getByRole('button').textContent).toContain('MO')
    await userEvent.click(screen.getByRole('button'))
    expect(onOpen).toHaveBeenCalledOnce()
    rerender(<AccountCard line="Or make an account" current onOpen={onOpen} />)
    expect(screen.getByRole('button', { name: /Sign in to Althar/ }).getAttribute('aria-current')).toBe('page')
    rerender(
      <AccountCard person={{ name: 'Mara Okafor' }} line="Signed out" faded attention="Sign in again" current={false} onOpen={onOpen} />,
    )
    expect(screen.getByRole('button', { name: /Mara Okafor.*Signed out.*Sign in again/ })).toBeTruthy()
  })

  it('keeps whose account it was, signed out without choosing to', () => {
    render(
      <SignInHero person={{ name: 'Mara Okafor' }} title="You were signed out from elsewhere" line="Your projects here still work.">
        <button type="button">Sign in again</button>
      </SignInHero>,
    )
    expect(screen.getByRole('heading', { name: 'You were signed out from elsewhere' })).toBeTruthy()
    expect(screen.getByText('MO')).toBeTruthy()
  })
})
