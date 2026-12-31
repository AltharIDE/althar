import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, waitFor, within } from 'storybook/test'

import { ACCOUNTS } from '../../fixtures/setup/setup'
import { States } from '../../storybook/States'
import { AccountSignIn } from './AccountSignIn'
import { Accounts, type AccountEntry, type AccountsProps } from './Accounts'

const meta = {
  title: 'Setup/Accounts',
  component: Accounts,
  parameters: { layout: 'padded' },
  decorators: [(Story) => <div style={{ maxWidth: 560 }}>{Story()}</div>],
  args: {
    agent: 'Codex',
    accounts: ACCOUNTS,
    onSignIn: fn(),
    onRename: fn(),
    onMove: fn(),
    onRemove: fn(),
    onAdd: fn(),
  },
} satisfies Meta<typeof Accounts>
export default meta
type Story = StoryObj<typeof meta>

/** One quiet line each: who it is and the plan that pays, a folder another tool made by where it is, out of usage until its reset, signed out with its way back in, and a key, per use, last. */
export const EveryState: Story = {
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('list', { name: 'Codex accounts' })).toBeInTheDocument()
    await expect(c.getByText('ChatGPT Pro')).toBeInTheDocument()
    await expect(c.getByText('until 14:00')).toBeInTheDocument()
    await expect(c.getByText('~/.codex-client · codex-profiles')).toBeInTheDocument()
    await expect(c.getByText('per use')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'Sign in' }))
    await expect(args.onSignIn).toHaveBeenCalledWith('acc_side')
    await userEvent.click(c.getByRole('button', { name: 'Add an account' }))
    await expect(args.onAdd).toHaveBeenCalled()
  },
}

/** An agent that reaches several providers, each with a sign-in of its own: each says how it is paid for, in place of the account's one word. */
export const Providers: Story = {
  args: {
    agent: 'OpenCode',
    accounts: [
      {
        id: 'acc_usual',
        name: 'Personal',
        place: { kind: 'usual' },
        state: { kind: 'ready', paid: 'key' },
        providers: [
          { name: 'OpenCode Go', paid: 'plan' },
          { name: 'OpenCode Zen', paid: 'key' },
        ],
      },
    ],
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('OpenCode Go')).toBeInTheDocument()
    await expect(c.getByText('on a plan')).toBeInTheDocument()
    await expect(c.getByText('per use')).toBeInTheDocument()
  },
}

/** One provider refused work lately, though the account is signed in: it is the button that signs it in, the other as it is. */
export const AProviderRefused: Story = {
  args: {
    agent: 'OpenCode',
    accounts: [
      {
        id: 'acc_usual',
        name: 'Personal',
        place: { kind: 'usual' },
        state: { kind: 'ready', paid: 'key' },
        providers: [
          { name: 'OpenCode Go', paid: 'plan', refused: true },
          { name: 'OpenCode Zen', paid: 'key' },
        ],
      },
    ],
  },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('OpenCode Zen')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'OpenCode Go: sign in again' }))
    await expect(args.onSignIn).toHaveBeenCalledWith('acc_usual')
  },
}

/**
 * Claude Code says when a claude.ai sign-in ends; the row says it only within its last days, in the signal's colour before
 * the plan's word. An end further off isn't said: all is well there.
 */
export const SignInEnds: Story = {
  args: {
    agent: 'Claude Code',
    accounts: [
      {
        id: 'acc_usual',
        name: 'Personal',
        place: { kind: 'usual' },
        state: { kind: 'ready', paid: 'plan' },
        who: 'you@kestrel.dev',
        plan: 'Claude Max',
      },
      {
        id: 'acc_work',
        name: 'Work',
        place: { kind: 'own' },
        state: { kind: 'ready', paid: 'plan' },
        who: 'you@halyard.co',
        plan: 'Claude Team',
        ends: { at: 'Mon 09:30' },
      },
      { id: 'acc_key', name: 'API', place: { kind: 'own' }, state: { kind: 'ready', paid: 'key' } },
    ],
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('sign-in ends by Mon 09:30')).toBeInTheDocument()
    await expect(c.getByText('Claude Max')).toBeInTheDocument()
    // Only the one that ends soon says so: Personal's far-off end, and a key, which has none, say nothing.
    await expect(c.getAllByText(/sign-in ends/)).toHaveLength(1)
  },
}

/** The agent's usual sign-in alone: no word on the order, which only matters with two. */
export const OnlyTheUsual: Story = {
  args: { accounts: ACCOUNTS.slice(0, 1) },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByText('Work starts at the top')).toBeNull()
    await expect(c.getAllByRole('listitem')).toHaveLength(1)
  },
}

/** The agent's usual sign-in, as OpenCode's “main”: it is removed like any, and its menu says the agent's own sign-in stays. */
export const TheUsualOneRemoved: Story = {
  args: {
    agent: 'OpenCode',
    accounts: [{ id: 'acc_main', name: 'main', place: { kind: 'usual' }, state: { kind: 'ready', paid: 'plan' } }],
  },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await userEvent.click(c.getByRole('button', { name: 'More for main' }))
    const page = within(canvasElement.ownerDocument.body)
    await expect(await page.findByRole('menuitem', { name: /Remove/ })).toHaveTextContent("OpenCode's own sign-in stays")
    await userEvent.click(page.getByRole('menuitem', { name: /Remove/ }))
    await expect(args.onRemove).toHaveBeenCalledWith('acc_main')
    // Its menu open again, for a picture of it.
    await userEvent.click(c.getByRole('button', { name: 'More for main' }))
    await page.findByRole('menuitem', { name: /Remove/ })
  },
}

/** One just removed, in its place for a moment: which, and Undo, which takes it back. */
export const JustRemoved: Story = {
  args: {
    accounts: ACCOUNTS.filter((account) => account.id !== 'acc_work'),
    removed: { name: 'Northwind', at: 1, onUndo: fn() },
  },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Removed Northwind')).toBeVisible()
    await userEvent.click(c.getByRole('button', { name: 'Undo' }))
    await expect(args.removed?.onUndo).toHaveBeenCalled()
  },
}

/** The last one removed: its Undo stands in the list, rather than the empty state, until the moment passes. */
export const TheLastRemoved: Story = {
  args: { agent: 'OpenCode', accounts: [], removed: { name: 'main', at: 0, onUndo: fn() } },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Removed main')).toBeVisible()
    await expect(c.queryByText('No accounts yet')).toBeNull()
  },
}

/** Still asking the agent who an account is signed in as; a plan the agent doesn't name says only that it is one. */
export const Checking: Story = {
  args: {
    accounts: [
      { id: 'acc_usual', name: 'Personal', place: { kind: 'usual' }, state: { kind: 'checking' } },
      { id: 'acc_work', name: 'work', place: { kind: 'own' }, state: { kind: 'ready', paid: 'plan' } },
      { id: 'acc_quiet', name: 'quiet', place: { kind: 'own' }, state: { kind: 'ready' } },
    ],
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Checking…')).toBeInTheDocument()
    await expect(c.getByText('on a plan')).toBeInTheDocument()
  },
}

/** A name too long for its line: one line, the whole of it on hover, and the way back in and the menu still at the end. */
export const LongName: Story = {
  args: {
    accounts: [
      { ...ACCOUNTS[0]!, name: 'The account the whole platform team shares for the weekend on-call rotation and its incident reviews' },
      ...ACCOUNTS.slice(1),
    ],
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByTitle(/^The account the whole platform team shares/)).toBeInTheDocument()
    await expect(c.getAllByRole('button', { name: /^More for/ }).length).toBeGreaterThan(0)
  },
}

/** Only shown, nothing to change: no menus, no way in, and no way to add one. */
export const JustTheList: Story = {
  args: { onSignIn: undefined, onRename: undefined, onMove: undefined, onRemove: undefined, onAdd: undefined },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.queryByRole('button')).toBeNull()
    await expect(c.getByText('Signed out')).toBeInTheDocument()
  },
}

/** None yet: what will be here, how one gets here, and Sign in, which starts the first, as the one module in place of the accounts and Add an account. */
export const NoneYet: Story = {
  args: { accounts: [] },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByRole('heading', { level: 3, name: 'Accounts' })).toBeVisible()
    await expect(c.getByText('No accounts yet')).toBeVisible()
    await expect(c.getByText('Sign in to Codex, and its work runs on that account.')).toBeVisible()
    await expect(c.getAllByRole('listitem')).toHaveLength(1)
    await expect(c.queryByRole('button', { name: 'Add an account' })).toBeNull()
    await userEvent.click(c.getByRole('button', { name: 'Sign in' }))
    await expect(args.onAdd).toHaveBeenCalled()
  },
}

/** The same at night. */
export const NoneYetDark: Story = { ...NoneYet, globals: { theme: 'dark' } }

/** None yet, where no sign-in starts from here: what and how, and nothing to press. */
export const NoneYetNoWayIn: Story = {
  args: { accounts: [], onAdd: undefined },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('No accounts yet')).toBeVisible()
    await expect(c.queryByRole('button')).toBeNull()
  },
}

/** A new account signing in, in the line it will take, after the plans and before the key: the lines under it count on past it, and nothing else starts a sign-in meanwhile. */
export const AddingInPlace: Story = {
  args: {
    signIn: {
      account: null,
      at: 4,
      node: (
        <AccountSignIn
          agent="Codex"
          position={5}
          step={{ kind: 'browser', host: 'chatgpt.com' }}
          ways={{ browser: 'ChatGPT' }}
          onWay={fn()}
          onDone={fn()}
          onCancel={fn()}
        />
      ),
    },
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('New account')).toBeInTheDocument()
    await expect(c.getByText('Approve on chatgpt.com in your browser')).toBeInTheDocument()
    await expect(c.getByRole('button', { name: 'Add an account' })).toBeDisabled()
    await expect(c.queryByRole('button', { name: 'Sign in' })).toBeNull()
    await expect(c.getByText('Signed out')).toBeInTheDocument()
  },
}

/** Signing one in again takes its own line. */
export const SigningInAgain: Story = {
  args: {
    signIn: {
      account: 'acc_side',
      node: (
        <AccountSignIn
          agent="Codex"
          position={4}
          account={{ name: 'side' }}
          step={{ kind: 'choose' }}
          ways={{ browser: 'ChatGPT', code: true }}
          onWay={fn()}
          onDone={fn()}
          onCancel={fn()}
        />
      ),
    },
  },
  play: async ({ canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getAllByText('side')).toHaveLength(1)
    await expect(c.getByRole('button', { name: 'Sign in again' })).toBeInTheDocument()
  },
}

/** A new one at the end, where a list with no key puts it. */
export const AddingAtTheEnd: Story = {
  args: {
    accounts: ACCOUNTS.slice(0, 2),
    signIn: {
      account: null,
      node: <AccountSignIn agent="Codex" position={3} step={{ kind: 'checking' }} ways={{}} onWay={fn()} onDone={fn()} onCancel={fn()} />,
    },
  },
  play: async ({ canvasElement }) => {
    const items = within(canvasElement).getAllByRole('listitem')
    await expect(items).toHaveLength(3)
    await expect(items[2]).toHaveTextContent('Checking who Codex signed in as…')
  },
}

/* Pausing and resuming, as the list follows. */
function Pausable(args: AccountsProps) {
  const [accounts, setAccounts] = useState<readonly AccountEntry[]>(args.accounts)
  return (
    <Accounts
      {...args}
      accounts={accounts}
      onPause={(id, paused) => {
        args.onPause?.(id, paused)
        setAccounts((now) => now.map((account) => (account.id === id ? { ...account, paused } : account)))
      }}
    />
  )
}

/** A row keeps its ⋯ out of the pointer's way until it is hovered or has focus: focused first, then pressed. */
async function openMenu(canvasElement: HTMLElement, name: string) {
  const more = within(canvasElement).getByRole('button', { name })
  more.focus()
  await userEvent.click(more)
}

/** A paused account stays in its place, signed in, and says Paused where it would say what pays; its menu has Resume in place of Pause, and it is never offered a sign-in. */
export const Paused: Story = {
  args: { accounts: ACCOUNTS.map((account) => (account.id === 'acc_usual' ? { ...account, paused: true } : account)), onPause: fn() },
  render: (args) => <Pausable {...args} />,
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    await expect(c.getByText('Paused')).toBeInTheDocument()
    // Its plan's word gives way to Paused, and the others are as they were.
    await expect(c.queryByText('ChatGPT Pro')).not.toBeInTheDocument()
    await expect(c.getByText('ChatGPT Team')).toBeInTheDocument()
    await openMenu(canvasElement, 'More for Personal')
    await userEvent.click(within(document.body).getByRole('menuitem', { name: /Resume/ }))
    await expect(args.onPause).toHaveBeenCalledWith('acc_usual', false)
    // At once: it shows as it was, and Pause is offered again.
    await waitFor(() => expect(c.queryByText('Paused')).not.toBeInTheDocument())
    await waitFor(() => expect(within(document.body).queryByRole('menu')).not.toBeInTheDocument())
    await openMenu(canvasElement, 'More for Northwind')
    await userEvent.click(within(document.body).getByRole('menuitem', { name: /Pause/ }))
    await expect(args.onPause).toHaveBeenCalledWith('acc_work', true)
    await expect(c.getByText('Paused')).toBeInTheDocument()
  },
}

const PAUSED_PERSONAL = ACCOUNTS.map((account) => (account.id === 'acc_usual' ? { ...account, paused: true } : account))

/** The menu of an account that runs work offers Pause, saying what it does. */
export const PauseMenu: Story = {
  args: { accounts: PAUSED_PERSONAL, onPause: fn(), onRename: fn(), onMove: fn(), onRemove: fn() },
  play: async ({ canvasElement }) => {
    await openMenu(canvasElement, 'More for Northwind')
    await expect(within(document.body).getByRole('menuitem', { name: /Pause/ })).toBeInTheDocument()
  },
}

/** The menu of a paused one offers Resume in its place. */
export const ResumeMenu: Story = {
  args: PauseMenu.args,
  play: async ({ canvasElement }) => {
    await openMenu(canvasElement, 'More for Personal')
    await expect(within(document.body).getByRole('menuitem', { name: /Resume/ })).toBeInTheDocument()
  },
}

/* Renaming, reordering and removing, as the list follows. */
function Editable(args: AccountsProps) {
  const [accounts, setAccounts] = useState<readonly AccountEntry[]>(args.accounts)
  return (
    <Accounts
      {...args}
      accounts={accounts}
      onRename={(id, name) => {
        void args.onRename?.(id, name)
        setAccounts((now) => now.map((account) => (account.id === id ? { ...account, name } : account)))
      }}
      onMove={(id, to) => {
        args.onMove?.(id, to)
        setAccounts((now) => {
          const at = now.findIndex((account) => account.id === id)
          const next = [...now]
          const [moved] = next.splice(at, 1)
          if (moved !== undefined) next.splice(to === 'up' ? at - 1 : at + 1, 0, moved)
          return next
        })
      }}
      onRemove={(id) => {
        args.onRemove?.(id)
        setAccounts((now) => now.filter((account) => account.id !== id))
      }}
    />
  )
}

/** Rename in its line from its menu, then move it up; what removing does depends on whose folder it is, the usual one's staying the agent's. */
export const Editing: Story = {
  render: (args) => <Editable {...args} />,
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    const page = within(canvasElement.ownerDocument.body)
    await userEvent.click(c.getByRole('button', { name: 'More for Northwind' }))
    await userEvent.click(await page.findByRole('menuitem', { name: 'Rename' }))
    const field = c.getByRole('textbox', { name: 'Name' })
    // Chosen from the menu, typing goes straight into the name.
    await waitFor(() => expect(field).toHaveFocus())
    await userEvent.keyboard('Work{Enter}')
    await expect(args.onRename).toHaveBeenCalledWith('acc_work', 'Work')
    // A name can't be emptied, and Escape leaves it as it was.
    await userEvent.click(c.getByRole('button', { name: 'More for Client' }))
    await userEvent.click(await page.findByRole('menuitem', { name: 'Rename' }))
    await userEvent.clear(c.getByRole('textbox', { name: 'Name' }))
    await userEvent.keyboard('{Enter}')
    await expect(c.getByRole('alert')).toHaveTextContent('Give it a name')
    await userEvent.type(c.getByRole('textbox', { name: 'Name' }), 'x{Escape}')
    await expect(c.getByText('Client')).toBeInTheDocument()
    await userEvent.click(c.getByRole('button', { name: 'More for Work' }))
    await userEvent.click(await page.findByRole('menuitem', { name: 'Move up' }))
    await expect(args.onMove).toHaveBeenCalledWith('acc_work', 'up')
    await userEvent.click(c.getByRole('button', { name: 'More for Personal' }))
    await expect(await page.findByRole('menuitem', { name: /Remove/ })).toHaveTextContent("Codex's own sign-in stays")
    await userEvent.click(page.getByRole('menuitem', { name: 'Sign in again' }))
    await expect(args.onSignIn).toHaveBeenCalledWith('acc_usual')
    // One in a folder of its own is signed out and its folder deleted; one a switcher made stays as it is.
    await userEvent.click(c.getByRole('button', { name: 'More for side' }))
    await expect(await page.findByRole('menuitem', { name: /Remove/ })).toHaveTextContent('Signs out and deletes its folder')
    await userEvent.keyboard('{Escape}')
    await userEvent.click(c.getByRole('button', { name: 'More for Client' }))
    await userEvent.click(await page.findByRole('menuitem', { name: /Remove/ }))
    await expect(args.onRemove).toHaveBeenCalledWith('acc_client')
    await expect(c.queryByText('Client')).toBeNull()
  },
}

/** The usual folder's account signed out, or signed in as someone else, each saying the agent's own command follows; or removed, its sign-in staying the agent's. */
export const UsualSignOut: Story = {
  args: { onSignOut: fn() },
  play: async ({ args, canvasElement }) => {
    const c = within(canvasElement)
    const page = within(canvasElement.ownerDocument.body)
    await userEvent.click(c.getByRole('button', { name: 'More for Personal' }))
    await expect(await page.findByRole('menuitem', { name: 'Remove' })).toHaveAccessibleDescription("Codex's own sign-in stays")
    await expect(await page.findByRole('menuitem', { name: 'Sign in again' })).toHaveAccessibleDescription(
      "Codex's own command switches too",
    )
    const signOut = await page.findByRole('menuitem', { name: 'Sign out' })
    await expect(signOut).toHaveAccessibleDescription("Signs out Codex's own command too")
    await userEvent.click(signOut)
    await expect(args.onSignOut).toHaveBeenCalledWith('acc_usual')
    // Any other account is removed, as before: no sign-out of its own.
    await userEvent.click(c.getByRole('button', { name: 'More for Northwind' }))
    await expect(await page.findByRole('menuitem', { name: /Remove/ })).toBeInTheDocument()
    await expect(page.queryByRole('menuitem', { name: 'Sign out' })).toBeNull()
    await expect(page.getByRole('menuitem', { name: 'Sign in again' })).not.toHaveAccessibleDescription()
  },
}

/** The usual folder's account's menu, open: sign in again or sign out, each saying the agent's own command follows. */
export const UsualMenu: Story = {
  args: { onSignOut: fn() },
  decorators: [(Story) => <div style={{ minHeight: 420 }}>{Story()}</div>],
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body)
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'More for Personal' }))
    await expect(await page.findByRole('menuitem', { name: 'Sign out' })).toBeInTheDocument()
  },
}

/** Every state, and the list where it is narrow: who moves under the name. */
export const AllStates: Story = {
  render: (args) => (
    <States
      size="wide"
      cells={[
        { state: 'every state', node: <Accounts {...args} /> },
        { state: 'one', node: <Accounts {...args} accounts={ACCOUNTS.slice(0, 1)} /> },
        {
          state: 'just the list',
          node: <Accounts {...args} onSignIn={undefined} onRename={undefined} onMove={undefined} onRemove={undefined} onAdd={undefined} />,
        },
        {
          state: 'adding',
          node: (
            <Accounts
              {...args}
              signIn={{
                account: null,
                at: 4,
                node: (
                  <AccountSignIn
                    agent="Codex"
                    position={5}
                    step={{ kind: 'choose' }}
                    ways={{ browser: 'ChatGPT', code: true, key: 'OpenAI API key' }}
                    onWay={fn()}
                    onDone={fn()}
                    onCancel={fn()}
                  />
                ),
              }}
            />
          ),
        },
        {
          state: 'narrow',
          node: (
            <div style={{ width: 340 }}>
              <Accounts {...args} />
            </div>
          ),
        },
      ]}
    />
  ),
}
