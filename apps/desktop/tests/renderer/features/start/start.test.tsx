import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import {
  API_VERSION,
  type AccountSignInState,
  type AgentStatus,
  ApiError,
  type ProjectSummary,
  SOCKET_CALLS,
  type Status,
} from '@althar/contracts'
import { RuntimeState } from '@althar/ui/foundations'

import { type Host, useServices } from '../../../../src/renderer/data/Services'
import { accountEntry } from '../../../../src/renderer/features/accounts/AgentAccounts'
import { clock } from '../../../../src/renderer/shared/words/time'
import { useAccountSignIn } from '../../../../src/renderer/features/accounts/useAccountSignIn'
import { HomeView } from '../../../../src/renderer/features/home/HomeView'
import { useHome } from '../../../../src/renderer/features/home/useHome'
import type { Section } from '../../../../src/renderer/features/settings/setting/sections'
import { SettingsPage } from '../../../../src/renderer/features/settings/SettingsPage'
import { openGuide, runtimeEntry, StartView } from '../../../../src/renderer/features/start/StartView'
import { type StartModel, useStart } from '../../../../src/renderer/features/start/useStart'
import { shortFolder } from '../../../../src/renderer/shared/words/folders'
import {
  agents,
  changed,
  connectionList,
  fakeClient,
  fakeHost,
  onLinuxWorkspace,
  project,
  remoteConnection,
  streamed,
  usual,
  withoutOpenCode,
} from '../../../fixtures'
import { withServices } from '../../../render'
import { foldersOnWorkspace } from '../../../../src/renderer/data/workspaceConnection'
import { draftsOf } from '../../../../src/renderer/features/newProject/draft'
import { openTheProject, seenTheTour, toTheProject } from '../../../welcome'

function Workspace({ start, onProject }: { start: StartModel; onProject: (id: string) => void }) {
  return <HomeView model={useHome()} start={start} onProject={onProject} onTalk={vi.fn()} onTask={vi.fn()} />
}

function Start({ onProject, onNew = () => {} }: { onProject: (id: string) => void; onNew?: () => void }) {
  const start = useStart()
  return (
    <StartView
      model={start}
      accounts={useAccountSignIn(start)}
      onProject={onProject}
      onNew={onNew}
      home={() => <Workspace start={start} onProject={onProject} />}
    />
  )
}

/* The Settings tab, on the agents. */
function Settings() {
  const [section, setSection] = useState<Section>('agents')
  return <SettingsPage start={useStart()} section={section} onSection={setSection} />
}

/** Codex, with the accounts given, as the runtime reads it: each read can be changed by the test. Here it signs in only in Terminal, unless given its ways. */
const codexWith = (...accounts: AgentStatus['accounts']) => withWays([], ...accounts)

const withWays = (ways: AgentStatus['ways'], ...accounts: AgentStatus['accounts']) => {
  let now: Status = { apiVersion: API_VERSION, appVersion: '0.0.0', agents: [{ ...agents[1]!, ways, accounts }] }
  return {
    status: vi.fn(async () => now),
    /** What the next read says. */
    next: (...next: AgentStatus['accounts']) => {
      now = { ...now, agents: [{ ...agents[1]!, ways, accounts: next }] }
    },
  }
}

/** The Codex accounts, on the Settings tab's agents: Codex opened by its module, where it isn't open already. */
const codexAccounts = async () => {
  const shown = screen.queryByRole('list', { name: 'Codex accounts' })
  if (shown !== null) return shown
  await userEvent.click(await screen.findByRole('button', { name: /^Codex/ }))
  return screen.findByRole('list', { name: 'Codex accounts' })
}

const work = { ...usual('acc_work', 'signed_in'), name: 'work', home: '/Users/me/work' }

describe('accounts in settings', () => {
  it('says where each account signs in and how it stands', () => {
    const now = new Date('2026-10-03T12:00:00')
    expect(shortFolder('/Users/me/.codex-work')).toBe('~/.codex-work')
    expect(shortFolder('/opt/homes/work')).toBe('/opt/homes/work')
    expect(accountEntry(usual('acc_1', 'signed_in'), now)).toEqual({
      id: 'acc_1',
      name: 'main',
      place: { kind: 'usual' },
      state: { kind: 'ready', paid: 'plan' },
    })
    const adopted = { ...usual('acc_2', 'signed_out'), name: 'Client', home: '/Users/me/.codex-client', adoptedFrom: 'codex-profiles' }
    expect(accountEntry(adopted, now)).toMatchObject({
      place: { kind: 'adopted', folder: '~/.codex-client', from: 'codex-profiles' },
      state: { kind: 'signedOut' },
    })
    const own = { ...usual('acc_3', 'signed_in'), home: '/Users/me/profile/accounts/acc_3', outUntil: '2026-10-03T14:00:00' }
    expect(accountEntry(own, now)).toMatchObject({ place: { kind: 'own' }, state: { kind: 'out' } })
    expect(accountEntry({ ...usual('acc_4', 'unknown') }, now).state).toEqual({ kind: 'ready' })
  })

  it('says when a sign-in ends only where the runtime says it ends soon, and nothing of an end further off', () => {
    const now = new Date('2026-10-03T12:00:00.000Z')
    const ends = (endsAt: string, endsSoon = false) => accountEntry({ ...usual('acc_1', 'signed_in'), endsAt, endsSoon }, now).ends
    // A month off: all is well, so the row says nothing of it.
    expect(ends('2026-11-02T12:00:00.000Z')).toBeUndefined()
    expect(ends('2026-10-05T12:00:00.000Z', true)).toEqual({ at: clock('2026-10-05T12:00:00.000Z', now) })
    // Past its end, its row says it is signed out instead: no end to say.
    expect(ends('2026-10-01T12:00:00.000Z')).toBeUndefined()
    expect(accountEntry(usual('acc_1', 'signed_in'), now).ends).toBeUndefined()
  })

  it('says Go and Zen each in its own state, the one that refused work lately as its button, and no provider it can’t place', () => {
    const providers = [
      { id: 'opencode-go', name: 'OpenCode Go', refusedAt: '2026-11-02T20:43:44.187Z', pays: 'plan' as const },
      { id: 'anthropic', name: 'Anthropic', refusedAt: null },
      { id: 'opencode', name: 'OpenCode Zen', refusedAt: null, pays: 'key' as const },
    ]
    expect(accountEntry({ ...usual('acc_5', 'signed_in'), providers })).toMatchObject({
      providers: [
        { name: 'OpenCode Go', paid: 'plan', refused: true },
        { name: 'OpenCode Zen', paid: 'key' },
      ],
      state: { kind: 'ready' },
    })
    expect(accountEntry({ ...usual('acc_5', 'signed_in'), providers })).not.toHaveProperty('who')
    // A fresh Go key puts it right: Go is on its plan again, nothing to sign in to.
    expect(accountEntry({ ...usual('acc_5', 'signed_in'), providers: [{ ...providers[0]!, refusedAt: null }] }).providers).toEqual([
      { name: 'OpenCode Go', paid: 'plan' },
    ])
    expect(accountEntry({ ...usual('acc_5', 'signed_in'), providers: [providers[1]!] })).not.toHaveProperty('providers')
  })

  it('offers no second account for an agent whose sign-in every folder shares', async () => {
    const one: Status = {
      apiVersion: API_VERSION,
      appVersion: '0.0.0',
      agents: [{ ...agents[1]!, accounts: [usual('acc_usual', 'signed_in')], addsAccounts: false }],
    }
    const { client } = fakeClient({ status: vi.fn(async () => one) })
    withServices(<Settings />, client)
    await codexAccounts()
    expect(screen.queryByRole('button', { name: 'Add an account' })).toBeNull()
  })

  it('signs a new account in in Terminal, in its line, says when it isn’t yet, and names it once it is', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'), work)
    const { client } = fakeClient({ status: codex.status })
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    expect(within(accounts).getByText('New account')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Sign in from a terminal' }))
    await waitFor(() => expect(client.addAccount).toHaveBeenCalledWith({ agentId: 'codex', name: 'Account 3' }))
    await waitFor(() => expect(client.signInAccount).toHaveBeenCalledWith({ accountId: 'acc_added' }))
    expect(await within(accounts).findByText('Finish signing in from the terminal')).toBeTruthy()
    // While it signs in, the list starts no other.
    expect(screen.getByRole('button', { name: 'Add an account' }).hasAttribute('disabled')).toBe(true)

    // Back from Terminal, not signed in yet.
    const made = { ...usual('acc_added', 'signed_out'), name: 'Account 3', home: '/Users/me/accounts/acc_added' }
    codex.next(usual('acc_usual', 'signed_in'), work, made)
    act(() => void window.dispatchEvent(new Event('focus')))
    expect(await within(accounts).findByText(/Not signed in yet\./)).toBeTruthy()
    // It is the sign-in's line, not one of its own.
    expect(within(accounts).getAllByText(/Account 3|New account/)).toHaveLength(1)

    // Signed in now: named in its line, Return keeps it.
    codex.next(usual('acc_usual', 'signed_in'), work, { ...made, signIn: 'signed_in', paidBy: 'plan' })
    await userEvent.click(within(accounts).getByRole('button', { name: 'Check again' }))
    const name = await within(accounts).findByRole('textbox', { name: 'Name this account' })
    expect((name as HTMLInputElement).value).toBe('Account 3')
    expect(within(screen.getByRole('group', { name: 'New account' })).getByText('on a plan')).toBeTruthy()
    await userEvent.clear(name)
    await userEvent.type(name, 'weekend{Enter}')
    await waitFor(() => expect(client.renameAccount).toHaveBeenCalledWith({ accountId: 'acc_added', name: 'weekend' }))
    await waitFor(() => expect(within(accounts).queryByRole('textbox', { name: 'Name this account' })).toBeNull())
  })

  it('signs in a new account the agent can’t tell is signed in, rather than taking it as signed in', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'))
    const { client } = fakeClient({ status: codex.status })
    vi.mocked(client.addAccount).mockImplementationOnce(async (input) => ({ ...usual('acc_added', 'unknown'), name: input.name }))
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.click(screen.getByRole('button', { name: 'Sign in from a terminal' }))
    await waitFor(() => expect(client.signInAccount).toHaveBeenCalledWith({ accountId: 'acc_added' }))
    // Back from Terminal, and still it can't tell: it says so, rather than taking it as signed in.
    codex.next(usual('acc_usual', 'signed_in'), { ...usual('acc_added', 'unknown'), name: 'Account 2' })
    act(() => void window.dispatchEvent(new Event('focus')))
    expect(await within(accounts).findByText(/Couldn’t tell if it signed in\./)).toBeTruthy()
  })

  it('keeps an account the person named, even when the screen closes before Althar has read the agents again', async () => {
    const codex = withWays(['browser', 'device'], usual('acc_usual', 'signed_in'))
    const done: AccountSignInState = { state: 'done', who: 'dana@northwind.io', plan: 'ChatGPT Team' }
    const { client } = fakeClient({ status: codex.status, getAccountSignIn: vi.fn(async () => done) })
    const view = withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Continue with ChatGPT' }))
    await within(accounts).findByRole('textbox', { name: 'Name this account' })
    // The agents' next read never comes back before the screen closes.
    vi.mocked(client.status).mockImplementation(() => new Promise(() => undefined))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Add account' }))
    view.unmount()
    expect(client.removeAccount).not.toHaveBeenCalled()
  })

  it('stops a sign-in in the browser that was left while it started', async () => {
    const codex = withWays(['browser', 'device'], usual('acc_usual', 'signed_in'))
    let started: (value: { flowId: string; state: AccountSignInState }) => void = () => undefined
    const { client } = fakeClient({
      status: codex.status,
      startAccountSignIn: vi.fn(() => new Promise<{ flowId: string; state: AccountSignInState }>((resolve) => (started = resolve))),
    })
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Continue with ChatGPT' }))
    await waitFor(() => expect(client.startAccountSignIn).toHaveBeenCalledWith({ accountId: 'acc_added', way: 'browser' }))
    // Left before the agent's login says it started: once it does, it is stopped.
    await userEvent.keyboard('{Escape}')
    started({ flowId: 'flow_late', state: { state: 'starting' } })
    await waitFor(() => expect(client.cancelAccountSignIn).toHaveBeenCalledWith({ flowId: 'flow_late' }))
  })

  it('stops a sign-in the screen was closed on, under way or still starting', async () => {
    const codex = withWays(['browser', 'device'], usual('acc_usual', 'signed_in'))
    let started: (value: { flowId: string; state: AccountSignInState }) => void = () => undefined
    const { client } = fakeClient({
      status: codex.status,
      startAccountSignIn: vi.fn(() => new Promise<{ flowId: string; state: AccountSignInState }>((resolve) => (started = resolve))),
    })
    const screenOne = withServices(<Settings />, client)
    let accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Continue with ChatGPT' }))
    await waitFor(() => expect(client.startAccountSignIn).toHaveBeenCalledWith({ accountId: 'acc_added', way: 'browser' }))
    // Closed before the agent's login says it started: once it does, it is stopped, and the account made for it goes.
    screenOne.unmount()
    await waitFor(() => expect(client.removeAccount).toHaveBeenCalledWith({ accountId: 'acc_added' }))
    started({ flowId: 'flow_closed', state: { state: 'starting' } })
    await waitFor(() => expect(client.cancelAccountSignIn).toHaveBeenCalledWith({ flowId: 'flow_closed' }))

    // Closed while it waits in the browser: stopped at once.
    const screenTwo = withServices(<Settings />, client)
    accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Continue with ChatGPT' }))
    started({ flowId: 'flow_open', state: { state: 'starting' } })
    await waitFor(() => expect(client.getAccountSignIn).toHaveBeenCalledWith({ flowId: 'flow_open' }))
    expect(client.cancelAccountSignIn).not.toHaveBeenCalledWith({ flowId: 'flow_open' })
    screenTwo.unmount()
    expect(client.cancelAccountSignIn).toHaveBeenCalledWith({ flowId: 'flow_open' })
  })

  it('signs a new account in in the browser, takes a pasted code, and names it as who signed in', async () => {
    const codex = withWays(['browser', 'device'], usual('acc_usual', 'signed_in'))
    const states: AccountSignInState[] = [
      { state: 'browser', link: 'https://auth.openai.com/oauth/authorize?x=1', paste: true, refused: null },
      { state: 'browser', link: 'https://auth.openai.com/oauth/authorize?x=1', paste: true, refused: 'Invalid code.' },
      { state: 'done', who: 'dana@northwind.io', plan: 'ChatGPT Team' },
    ]
    let at = 0
    const { client } = fakeClient({ status: codex.status, getAccountSignIn: vi.fn(async () => states[Math.min(at, states.length - 1)]!) })
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Continue with ChatGPT' }))
    await waitFor(() => expect(client.startAccountSignIn).toHaveBeenCalledWith({ accountId: 'acc_added', way: 'browser' }))
    expect(await within(accounts).findByText('Approve on chatgpt.com in your browser')).toBeTruthy()
    // A code the page showed goes to the agent; one it turns down says so.
    await userEvent.click(await within(accounts).findByRole('button', { name: 'Paste a code' }))
    await userEvent.type(within(accounts).getByRole('textbox', { name: 'The code chatgpt.com showed' }), 'AB12{Enter}')
    expect(client.pasteAccountSignInCode).toHaveBeenCalledWith({ flowId: 'flow_account', code: 'AB12' })
    at = 1
    expect(await within(accounts).findByText('Invalid code.')).toBeTruthy()
    at = 2
    const name = await within(accounts).findByRole('textbox', { name: 'Name this account' })
    expect((name as HTMLInputElement).value).toBe('Account 2')
    expect(within(accounts).getByText('dana@northwind.io')).toBeTruthy()
    expect(within(accounts).getByText('ChatGPT Team')).toBeTruthy()
    await userEvent.click(within(accounts).getByRole('button', { name: 'Add account' }))
    await waitFor(() => expect(within(accounts).queryByRole('textbox', { name: 'Name this account' })).toBeNull())
  })

  it('gives a one-time code with its page, signs one in again by its ways, and leaves the agent’s login when left', async () => {
    const codex = withWays(['browser', 'device'], usual('acc_usual', 'signed_in'), {
      ...usual('acc_x', 'signed_out'),
      name: 'x',
      home: '/x',
    })
    let finished = false
    const getAccountSignIn = vi.fn(async (): Promise<AccountSignInState> =>
      finished
        ? { state: 'done', who: null, plan: null }
        : {
            state: 'device',
            code: 'LNBY-V0Q5J',
            page: 'https://auth.openai.com/codex/device',
            expiresAt: new Date(Date.now() + 14 * 60_000).toISOString(),
          },
    )
    const { client } = fakeClient({ status: codex.status, getAccountSignIn })
    const open = vi.spyOn(window, 'open').mockImplementation(() => null)
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(within(accounts).getByRole('button', { name: 'Sign in' }))
    expect(within(accounts).getByRole('button', { name: 'Sign in again' })).toBeTruthy()
    await userEvent.click(within(accounts).getByRole('button', { name: 'A code' }))
    await waitFor(() => expect(client.startAccountSignIn).toHaveBeenCalledWith({ accountId: 'acc_x', way: 'device' }))
    expect(await within(accounts).findByText('LNBY-V0Q5J')).toBeTruthy()
    expect(within(accounts).getByText('Enter the code at auth.openai.com/codex/device')).toBeTruthy()
    expect(within(accounts).getByText('lasts 14 min')).toBeTruthy()
    await userEvent.click(within(accounts).getByRole('button', { name: 'Open the page' }))
    expect(open).toHaveBeenCalledWith('https://auth.openai.com/codex/device', '_blank')
    expect(await within(accounts).findByText('Waiting for the code')).toBeTruthy()
    // Another way stops the agent's login, and offers the ways again.
    await userEvent.click(within(accounts).getByRole('button', { name: 'Another way' }))
    expect(client.cancelAccountSignIn).toHaveBeenCalledWith({ flowId: 'flow_account' })
    expect(within(accounts).getByRole('button', { name: 'In a terminal' })).toBeTruthy()
    // Signed in again: back to its line, nothing to name.
    await userEvent.click(within(accounts).getByRole('button', { name: 'Sign in again' }))
    finished = true
    await waitFor(() => expect(within(accounts).queryByRole('group', { name: 'Signing x in' })).toBeNull())
    open.mockRestore()
  })

  it('removes the account made for a sign-in that is left, by Cancel or Escape', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'))
    const { client } = fakeClient({ status: codex.status })
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.click(screen.getByRole('button', { name: 'Sign in from a terminal' }))
    await within(accounts).findByText('Finish signing in from the terminal')
    await userEvent.click(within(accounts).getByRole('button', { name: 'Cancel signing in' }))
    await waitFor(() => expect(client.removeAccount).toHaveBeenCalledWith({ accountId: 'acc_added' }))

    // Escape in the sign-in leaves it; nothing was made yet, so nothing is removed.
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.keyboard('{Escape}')
    await waitFor(() => expect(within(accounts).queryByText('New account')).toBeNull())
    expect(client.removeAccount).toHaveBeenCalledTimes(1)
  })

  it('opens Terminal again, and goes back to the ways in, removing the account made, signed out or not', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'))
    const removeAccount = vi.fn(async ({ anyway }: { anyway?: boolean }) => {
      if (anyway !== true) throw new ApiError({ reason: 'SignOutFailed', message: 'Althar couldn’t sign this account out.' })
    })
    const { client } = fakeClient({ status: codex.status, removeAccount })
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.click(screen.getByRole('button', { name: 'Sign in from a terminal' }))
    await waitFor(() => expect(client.signInAccount).toHaveBeenCalledTimes(1))
    await userEvent.click(await within(accounts).findByRole('button', { name: 'Open the terminal again' }))
    await waitFor(() => expect(client.signInAccount).toHaveBeenCalledTimes(2))

    // Another way: the account made goes, signed out or not.
    await userEvent.click(within(accounts).getByRole('button', { name: 'Another way' }))
    await waitFor(() => expect(removeAccount).toHaveBeenLastCalledWith({ accountId: 'acc_added', anyway: true }))
    expect(within(accounts).getByRole('button', { name: 'Sign in from a terminal' })).toBeTruthy()
  })

  it('says what stopped a new account, and removes one made after the sign-in was left', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'))
    const { client } = fakeClient({ status: codex.status })
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))

    // The runtime turning the new account down says why, and goes back to the ways in.
    vi.mocked(client.addAccount).mockRejectedValueOnce(new ApiError({ reason: 'AccountFailed', message: 'No room for another folder.' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Sign in from a terminal' }))
    expect(await within(accounts).findByText('No room for another folder.')).toBeTruthy()
    await userEvent.click(within(accounts).getByRole('button', { name: 'Try again' }))
    expect(within(accounts).getByRole('button', { name: 'Sign in from a terminal' })).toBeTruthy()

    // Left while the account was being made: it goes once it is.
    let made: (account: Awaited<ReturnType<typeof client.addAccount>>) => void = () => {}
    vi.mocked(client.addAccount).mockImplementationOnce(() => new Promise((resolve) => void (made = resolve)))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Sign in from a terminal' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Cancel signing in' }))
    await act(async () => made({ ...usual('acc_late', 'signed_out'), name: 'Account 2', home: '/late' }))
    await waitFor(() => expect(client.removeAccount).toHaveBeenCalledWith({ accountId: 'acc_late' }))
    expect(client.signInAccount).not.toHaveBeenCalled()
  })

  it('says a key is paid per use when it is named', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'))
    const { client } = fakeClient({
      status: codex.status,
      addAccount: vi.fn(async () => ({ ...usual('acc_key', 'signed_in'), name: 'Account 2', home: '/key', paidBy: 'key' as const })),
    })
    withServices(<Settings />, client)
    await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.click(screen.getByRole('button', { name: 'Sign in from a terminal' }))
    expect(await within(screen.getByRole('group', { name: 'New account' })).findByText('per use')).toBeTruthy()
  })

  it('adds a folder a switcher made, or one the person picks, and goes back to the ways in, removing what a way made', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'))
    const { client } = fakeClient({
      status: codex.status,
      addAccount: vi.fn(async (input: { readonly agentId: string; readonly name: string; readonly grant?: string }) => ({
        ...usual('acc_added', 'signed_in'),
        name: input.name,
        home: '/Users/me/.codex-work',
        adoptedFrom: 'codex-profiles',
      })),
    })
    const host = fakeHost({ pickFolder: vi.fn(async () => 'grant_chosen') })
    withServices(<Settings />, client, host)
    const accounts = await codexAccounts()
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await waitFor(() => expect(client.findAccounts).toHaveBeenCalledWith('codex'))
    await userEvent.click(within(accounts).getByRole('button', { name: 'A folder on this Mac' }))
    expect(within(accounts).getByText('~/.codex-work · codex-profiles')).toBeTruthy()
    await userEvent.click(within(accounts).getByRole('button', { name: 'Add it' }))
    await waitFor(() => expect(client.addAccount).toHaveBeenCalledWith({ agentId: 'codex', name: 'work', grant: 'grant_work' }))
    // Already signed in there: straight to its name.
    expect(((await within(accounts).findByRole('textbox', { name: 'Name this account' })) as HTMLInputElement).value).toBe('work')
    await userEvent.click(within(accounts).getByRole('button', { name: 'Add account' }))
    await waitFor(() => expect(within(accounts).queryByRole('textbox', { name: 'Name this account' })).toBeNull())
    expect(client.renameAccount).not.toHaveBeenCalled()

    // A folder the person picks, then back to the ways in: what it made goes.
    await userEvent.click(screen.getByRole('button', { name: 'Add an account' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'A folder on this Mac' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Another folder…' }))
    expect(host.pickFolder).toHaveBeenCalledWith('account')
    await waitFor(() => expect(client.addAccount).toHaveBeenLastCalledWith({ agentId: 'codex', name: 'Account 2', grant: 'grant_chosen' }))
    await within(accounts).findByRole('textbox', { name: 'Name this account' })
    await userEvent.click(within(accounts).getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(client.removeAccount).toHaveBeenCalledWith({ accountId: 'acc_added' }))
  })

  it('signs an account in again in Terminal, or says the line to run where Terminal can’t open, and says what stopped it', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'), { ...usual('acc_x', 'signed_out'), name: 'x', home: '/x' })
    const signInAccount = vi.fn(async () => ({ line: 'CODEX_HOME=/x codex login', opened: false }))
    const { client } = fakeClient({ status: codex.status, signInAccount })
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(within(accounts).getByRole('button', { name: 'Sign in' }))
    expect(signInAccount).toHaveBeenCalledWith({ accountId: 'acc_x' })
    expect(await within(accounts).findByText('Run this in a terminal to sign in')).toBeTruthy()
    expect(within(accounts).getByText('CODEX_HOME=/x codex login')).toBeTruthy()
    // Another way goes back to its ways in, here only Terminal.
    expect(within(accounts).getByRole('button', { name: 'Another way' })).toBeTruthy()

    // Signed in, it goes back to its line.
    codex.next(usual('acc_usual', 'signed_in'), { ...usual('acc_x', 'signed_in'), name: 'x', home: '/x' })
    await userEvent.click(within(accounts).getByRole('button', { name: 'Check again' }))
    await waitFor(() => expect(within(accounts).queryByText('Run this in a terminal to sign in')).toBeNull())

    // The agent's sign-in failing to start says so, and tries again.
    signInAccount.mockRejectedValueOnce(new ApiError({ reason: 'NotInstalled', message: 'codex isn’t installed' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'More for x' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Sign in again' }))
    expect(await within(accounts).findByText('codex isn’t installed')).toBeTruthy()
    // Try again goes back to its ways in.
    await userEvent.click(within(accounts).getByRole('button', { name: 'Try again' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'Sign in from a terminal' }))
    await waitFor(() => expect(signInAccount).toHaveBeenCalledTimes(3))
  })

  it('renames, moves and removes accounts', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'), work)
    const { client } = fakeClient({ status: codex.status })
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(within(accounts).getByRole('button', { name: 'More for work' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    await userEvent.clear(within(accounts).getByRole('textbox', { name: 'Name' }))
    await userEvent.type(within(accounts).getByRole('textbox', { name: 'Name' }), 'work plan{Enter}')
    await waitFor(() => expect(client.renameAccount).toHaveBeenCalledWith({ accountId: 'acc_work', name: 'work plan' }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'More for work' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Move up' }))
    await waitFor(() => expect(client.orderAccounts).toHaveBeenCalledWith({ agentId: 'codex', accountIds: ['acc_work', 'acc_usual'] }))
    await userEvent.click(within(accounts).getByRole('button', { name: 'More for work' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: /Remove/ }))
    await waitFor(() => expect(client.removeAccount).toHaveBeenCalledWith({ accountId: 'acc_work' }))
  })

  it('opens the next rename of an account on the name that didn’t go through', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'), work)
    const { client } = fakeClient({ status: codex.status })
    vi.mocked(client.renameAccount).mockRejectedValueOnce(new ApiError({ reason: 'SqlError', message: 'Althar couldn’t record that.' }))
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    const rename = async () => {
      await userEvent.click(within(accounts).getByRole('button', { name: 'More for work' }))
      await userEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
      return within(accounts).getByRole('textbox', { name: 'Name' })
    }
    await userEvent.clear(await rename())
    await userEvent.keyboard('work plan{Enter}')
    expect(await screen.findByText('Althar couldn’t record that.')).toBeTruthy()
    expect(await rename()).toHaveProperty('value', 'work plan')
  })

  it('offers to remove an account anyway when its sign-out didn’t work, saying its sign-in may stay', async () => {
    const codex = codexWith(usual('acc_usual', 'signed_in'), { ...usual('acc_x', 'signed_in'), name: 'x', home: '/x' })
    const { client } = fakeClient({
      removeAccount: vi.fn(async ({ anyway }: { anyway?: boolean }) => {
        if (anyway !== true)
          throw new ApiError({
            reason: 'SignOutFailed',
            message: "Couldn't sign this account out. Try again, or remove it anyway: its sign-in may stay on this computer.",
          })
      }),
      status: codex.status,
    })
    withServices(<Settings />, client)
    const accounts = await codexAccounts()
    await userEvent.click(within(accounts).getByRole('button', { name: 'More for x' }))
    await userEvent.click(await screen.findByRole('menuitem', { name: /Remove/ }))
    expect((await screen.findByRole('alert')).textContent).toContain('its sign-in may stay on this computer')
    await userEvent.click(screen.getByRole('button', { name: 'Remove anyway' }))
    await waitFor(() => expect(client.removeAccount).toHaveBeenLastCalledWith({ accountId: 'acc_x', anyway: true }))
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Remove anyway' })).toBeNull())
  })
})

describe('the start', () => {
  it('shows the workspace once there are projects, and opens one', async () => {
    const onProject = vi.fn()
    const { client, emit, watching } = fakeClient()
    withServices(<Start onProject={onProject} />, client)
    const projects = await screen.findByRole('complementary', { name: 'Projects' })
    await userEvent.click(await within(projects).findByRole('button', { name: /^kestrel/ }))
    expect(onProject).toHaveBeenCalledWith('p1')

    // A change to a project reads the list again; a change to anything else doesn't.
    // The home shows the agents as the runtime last checked them: they are asked again once a launch, and when the window comes back.
    expect(client.status).not.toHaveBeenCalledWith({ recheck: true })
    emit(changed('task', 't1'))
    emit(changed('thread_item', 'i1'))
    emit(streamed('i1', 'Hi'))
    await waitFor(() => expect(client.listProjects).toHaveBeenCalledTimes(2))
    // The window watches once, for the projects and the home alike.
    expect(watching).toHaveLength(1)
  })

  it('keeps the welcome on show over the project made on its way, with its code hosts, then its trackers, until its last step opens it', async () => {
    const onProject = vi.fn()
    let projects: ReadonlyArray<ProjectSummary> = []
    const { client } = fakeClient({
      listProjects: vi.fn(async () => ({ cursor: 0, projects })),
      readFolder: vi.fn(async () => ({
        kind: 'repository' as const,
        name: 'kestrel',
        repositories: [{ path: '/Users/me/Projects/kestrel', folder: null, name: 'kestrel', branch: 'main', remote: null }],
        project: null,
      })),
      openProject: vi.fn(async () => {
        projects = [project]
        return project
      }),
    })
    seenTheTour()
    withServices(<Start onProject={onProject} />, client, fakeHost())
    await toTheProject()
    await userEvent.click(await screen.findByRole('button', { name: /Choose a folder/ }))
    const read = vi.mocked(client.listProjects).mock.calls.length
    await userEvent.click(await screen.findByRole('button', { name: /Make the project/ }))
    // The projects are read again with it in them, and the welcome stays: where its code is, then a tracker.
    const hosts = await screen.findByRole('list', { name: 'Code hosts' })
    await waitFor(() => expect(vi.mocked(client.listProjects).mock.calls.length).toBeGreaterThan(read))
    expect(within(hosts).getByText('GitHub')).toBeTruthy()
    expect(within(hosts).getByText(/kestrel’s code is here/)).toBeTruthy()
    expect(within(hosts).queryByText('Linear')).toBeNull()
    expect(screen.queryByRole('complementary', { name: 'Projects' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Not now' }))
    const trackers = await screen.findByRole('list', { name: 'Trackers' })
    expect(within(trackers).getByText('Linear')).toBeTruthy()
    expect(within(trackers).queryByText('GitHub')).toBeNull()
    // Its walk in opens in place of the list, with the way back to it.
    await userEvent.click(within(trackers).getByRole('button', { name: 'Connect' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Back to trackers' }))
    expect(await screen.findByRole('list', { name: 'Trackers' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Open kestrel' }))
    expect(onProject).toHaveBeenCalledWith('p1')
    // Over, the window shows the workspace it now has.
    expect(await screen.findByRole('complementary', { name: 'Projects' })).toBeTruthy()
  })

  it('signs an agent in from its row, in its own walk under it', async () => {
    const { client } = fakeClient({ listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
    seenTheTour()
    withServices(<Start onProject={vi.fn()} />, client, fakeHost())
    // OpenCode is signed out, and signs in only in Terminal: its account, named, signs in again.
    await userEvent.click(await screen.findByRole('button', { name: 'Sign in' }))
    await waitFor(() => expect(client.signInAccount).toHaveBeenCalledWith({ accountId: 'acc_opencode' }))
    expect(await screen.findByRole('group', { name: 'Signing main in' })).toBeTruthy()
  })

  it('offers to download an agent that isn’t on this Mac, says it downloads, and why it didn’t finish', async () => {
    let installing = false
    let finish: () => void = () => {}
    const { client } = fakeClient({
      listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })),
      status: vi.fn(async () => ({
        apiVersion: API_VERSION,
        appVersion: '0.0.0',
        agents: withoutOpenCode.map((agent) =>
          agent.id === 'opencode' ? { ...agent, download: { size: '45 MB', installing, pinned: null } } : agent,
        ),
      })),
      // The download runs until the test lets it end, so its row is seen downloading however slow the machine.
      installAgent: vi.fn(async () => {
        installing = true
        await new Promise<void>((resolve) => (finish = resolve))
        installing = false
        throw new ApiError({ reason: 'InstallFailed', message: 'GitHub couldn’t be reached to find OpenCode.' })
      }),
    })
    seenTheTour()
    withServices(<Start onProject={vi.fn()} />, client, fakeHost())
    // Under those on this Mac, a tile of its own: its size on its button, and no long note.
    const away = await screen.findByRole('list', { name: 'Agents not on this Mac' })
    expect(within(away).getByText('OpenCode')).toBeTruthy()
    expect(screen.queryByText(/latest release from GitHub/)).toBeNull()
    await userEvent.click(within(away).getByRole('button', { name: 'Download OpenCode, 45 MB' }))
    expect(client.installAgent).toHaveBeenCalledWith({ agentId: 'opencode' })
    expect(await screen.findByText('Downloading, 45 MB…')).toBeTruthy()
    finish()
    expect((await screen.findByRole('alert')).textContent).toBe('GitHub couldn’t be reached to find OpenCode.')
    expect(screen.getByRole('button', { name: 'Try again to download OpenCode, 45 MB' })).toBeTruthy()
  })

  it('offers the repositories found where people keep code, and makes the first project of those ticked', async () => {
    const onProject = vi.fn()
    const findRepositories = vi.fn(async () => ({
      lookedIn: ['~/Projects', '~/code'],
      repositories: [
        { id: 'r1', name: 'kestrel', where: '~/Projects/kestrel', branch: 'main', worked: Date.now() - 2 * 3600_000 },
        { id: 'r2', name: 'halyard', where: '~/code/halyard', branch: null, worked: 0 },
      ],
    }))
    const root = (grant: string) => (grant === 'grant_r1' ? '/Users/me/Projects/kestrel' : '/Users/me/code/halyard')
    const readFolder = vi.fn(async ({ grant }: { grant: string }) => ({
      kind: 'repository' as const,
      name: grant,
      repositories: [{ path: root(grant), folder: null, name: grant, branch: 'main', remote: null }],
      project: null,
    }))
    const { client } = fakeClient({ listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })), readFolder })
    const host = fakeHost({ findRepositories })
    seenTheTour()
    withServices(<Start onProject={onProject} />, client, host)
    await toTheProject()
    const found = await screen.findByRole('list', { name: 'Repositories for the project' })
    expect(
      within(found)
        .getByRole('checkbox', { name: /kestrel/ })
        .closest('label')?.textContent,
    ).toBe('kestrel~/Projects/kestrelmain · 2h ago')
    expect(
      within(found)
        .getByRole('checkbox', { name: /halyard/ })
        .closest('label')?.textContent,
    ).toBe('halyard~/code/halyard')
    // Nothing is granted until the project is made.
    await userEvent.click(within(found).getByRole('checkbox', { name: /halyard/ }))
    await userEvent.click(within(found).getByRole('checkbox', { name: /kestrel/ }))
    const name = screen.getByRole('textbox', { name: 'Project name' })
    expect((name as HTMLInputElement).value).toBe('halyard')
    expect(host.grantFound).not.toHaveBeenCalled()
    await userEvent.clear(name)
    await userEvent.type(name, 'Halyard')
    fireEvent.keyDown(window, { key: 'Enter', metaKey: true })
    // Made, the welcome goes on to its code host and a tracker; its last step opens it.
    expect(await screen.findByRole('heading', { name: 'Pull requests' })).toBeTruthy()
    expect(onProject).not.toHaveBeenCalled()
    await openTheProject()
    await waitFor(() => expect(onProject).toHaveBeenCalledWith('p1'))
    expect(host.grantFound).toHaveBeenCalledWith('r2')
    expect(host.grantFound).toHaveBeenCalledWith('r1')
    expect(client.openProject).toHaveBeenCalledWith({
      grant: 'grant_r2',
      name: 'Halyard',
      repositories: [
        { grant: 'grant_r2', path: '/Users/me/code/halyard' },
        { grant: 'grant_r1', path: '/Users/me/Projects/kestrel' },
      ],
    })
  })

  it('asks about crash reports once, as one quiet line with its switch at the foot of the welcome’s agents, on until turned off', async () => {
    const { client } = fakeClient({ listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
    const host = fakeHost()
    seenTheTour()
    const view = withServices(<Start onProject={vi.fn()} />, client, host)
    const crashes = await screen.findByRole('switch', { name: 'Crash reports' })
    await waitFor(() => expect(crashes.getAttribute('aria-checked')).toBe('true'))
    expect(document.getElementById(crashes.getAttribute('aria-describedby') ?? '')?.textContent).toBe(
      'go to Althar’s team. Never your code or any name.',
    )
    // Not a dialog, and nothing waits on it.
    expect(screen.queryByRole('dialog')).toBeNull()
    await userEvent.click(crashes)
    expect(host.setPreference).toHaveBeenLastCalledWith('crashReports', false)
    await waitFor(() => expect(crashes.getAttribute('aria-checked')).toBe('false'))
    view.unmount()

    // DO_NOT_TRACK keeps it off, and the line says so.
    seenTheTour()
    withServices(
      <Start onProject={vi.fn()} />,
      fakeClient({ listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) }).client,
      fakeHost({ doNotTrack: true }),
    )
    const locked = await screen.findByRole('switch', { name: 'Crash reports' })
    expect(locked.getAttribute('aria-checked')).toBe('false')
    expect((locked as HTMLButtonElement).disabled).toBe(true)
    expect(document.getElementById(locked.getAttribute('aria-describedby') ?? '')?.textContent).toBe('are off while DO_NOT_TRACK is set.')
  })

  it('adds a folder from anywhere, picked, by ⌘N or dropped, each of several repositories ticked, and opens one alone as itself', async () => {
    const onProject = vi.fn()
    const found = (name: string, at: string) => ({ path: `${at}/${name}`, folder: null, name, branch: 'main', remote: null })
    const readFolder = vi.fn(async ({ grant }: { grant: string }) =>
      grant === 'grant_picked'
        ? { kind: 'folder' as const, name: 'work', repositories: [found('api', '/w'), found('web', '/w')], project: null }
        : {
            kind: 'inside' as const,
            name: 'docs',
            repositories: [{ path: '/m/mono', folder: 'docs', name: 'mono', branch: 'main', remote: null }],
            project: null,
          },
    )
    const { client } = fakeClient({ listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })), readFolder })
    const host = fakeHost()
    seenTheTour()
    withServices(<Start onProject={onProject} />, client, host)
    await toTheProject()
    await userEvent.click(await screen.findByRole('button', { name: /Choose a folder/ }))
    const list = screen.getByRole('list', { name: 'Repositories for the project' })
    expect(within(list).getByRole('checkbox', { name: /api/ }).getAttribute('aria-checked')).toBe('true')
    expect(within(list).getByRole('checkbox', { name: /web/ }).getAttribute('aria-checked')).toBe('true')
    expect((screen.getByRole('textbox', { name: 'Project name' }) as HTMLInputElement).value).toBe('api')
    // Picked again, nothing new is listed twice.
    fireEvent.keyDown(window, { key: 'n', metaKey: true })
    await waitFor(() => expect(host.pickFolder).toHaveBeenCalledTimes(2))
    expect(within(list).getAllByRole('checkbox', { name: /api/ })).toHaveLength(1)

    // A folder inside a repository, dropped: with others, it isn't made a part of the project (ADR-025).
    // Dropped anywhere on the screen: on the list, here.
    fireEvent.drop(list, { dataTransfer: { types: ['Files'], files: [new File([], 'docs')] } })
    expect(await within(list).findByRole('checkbox', { name: /docs.*~?\/m\/mono\/docs/ })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /Make the project/ }))
    expect(await screen.findByText('docs is inside mono. Add mono instead.')).toBeTruthy()
    expect(client.openProject).not.toHaveBeenCalled()
    // Alone, it opens as the folder it is.
    await userEvent.click(within(list).getByRole('checkbox', { name: /api/ }))
    await userEvent.click(within(list).getByRole('checkbox', { name: /web/ }))
    await userEvent.click(screen.getByRole('button', { name: /Make the project/ }))
    await openTheProject()
    await waitFor(() => expect(onProject).toHaveBeenCalledWith('p1'))
    expect(client.openProject).toHaveBeenCalledWith({ grant: 'grant_dropped', name: 'docs' })
  })

  it('makes the first project once, however often ⌘⏎ is pressed, and leaves the keys typed into a form to the form', async () => {
    const onProject = vi.fn()
    let made: (made: ProjectSummary) => void = () => undefined
    const { client } = fakeClient({
      listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })),
      readFolder: vi.fn(async () => ({
        kind: 'repository' as const,
        name: 'kestrel',
        repositories: [{ path: '/Users/me/Projects/kestrel', folder: null, name: 'kestrel', branch: 'main', remote: null }],
        project: null,
      })),
    })
    const opened = client.openProject
    vi.mocked(client.openProject).mockImplementation(() => new Promise((resolve) => (made = resolve)))
    const host = fakeHost({
      findRepositories: vi.fn(async () => ({
        lookedIn: ['~/Projects'],
        repositories: [{ id: 'r1', name: 'kestrel', where: '~/Projects/kestrel', branch: 'main', worked: 0 }],
      })),
    })
    seenTheTour()
    withServices(<Start onProject={onProject} />, client, host)
    await toTheProject()
    await screen.findByRole('heading', { name: 'Your first project' })

    // Typed into an account's form, such as its key, ⌘⏎ and ⌘N are the form's.
    const form = document.createElement('form')
    const key = document.createElement('input')
    form.append(key)
    ;(await screen.findByRole('list', { name: 'Repositories for the project' })).append(form)
    fireEvent.keyDown(key, { key: 'Enter', metaKey: true })
    fireEvent.keyDown(key, { key: 'n', metaKey: true })
    expect(screen.queryByText('Tick a repository, or add a folder.')).toBeNull()
    expect(host.pickFolder).not.toHaveBeenCalled()
    form.remove()

    await userEvent.click(screen.getByRole('checkbox', { name: /kestrel/ }))
    fireEvent.keyDown(window, { key: 'Enter', metaKey: true })
    fireEvent.keyDown(window, { key: 'Enter', metaKey: true })
    await waitFor(() => expect(opened).toHaveBeenCalledTimes(1))
    fireEvent.keyDown(window, { key: 'Enter', metaKey: true })
    act(() => made(project))
    // On past it, ⌘⏎ makes nothing more.
    expect(await screen.findByRole('heading', { name: 'Pull requests' })).toBeTruthy()
    fireEvent.keyDown(window, { key: 'Enter', metaKey: true })
    await openTheProject()
    await waitFor(() => expect(onProject).toHaveBeenCalledWith('p1'))
    expect(opened).toHaveBeenCalledTimes(1)
  })

  it('makes no project of a repository found that is now a folder of others', async () => {
    const inner = { path: '/Users/me/Projects/kestrel/inner', folder: null, name: 'inner', branch: 'main', remote: null }
    const { client } = fakeClient({
      listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })),
      readFolder: vi.fn(async () => ({ kind: 'folder' as const, name: 'kestrel', repositories: [inner], project: null })),
    })
    const host = fakeHost({
      findRepositories: vi.fn(async () => ({
        lookedIn: ['~/Projects'],
        repositories: [{ id: 'r1', name: 'kestrel', where: '~/Projects/kestrel', branch: 'main', worked: 0 }],
      })),
    })
    seenTheTour()
    withServices(<Start onProject={vi.fn()} />, client, host)
    await toTheProject()
    await userEvent.click(await screen.findByRole('checkbox', { name: /kestrel/ }))
    await userEvent.click(screen.getByRole('button', { name: /Make the project/ }))
    expect(await screen.findByText('kestrel isn’t a git repository any more.')).toBeTruthy()
    expect(client.openProject).not.toHaveBeenCalled()
  })

  it('says what went wrong making the first project, and when nothing was found or the runtime can’t answer', async () => {
    const readFolder = vi
      .fn()
      .mockResolvedValueOnce({ kind: 'folder' as const, name: 'empty', repositories: [], project: null })
      .mockRejectedValueOnce(new ApiError({ reason: 'NotFound', message: 'That folder isn’t there any more.' }))
    const failure = new ApiError({ reason: 'GitFailed', message: 'Git couldn’t read it.' })
    const { client } = fakeClient({
      listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })),
      readFolder,
      openProject: vi.fn(async () => Promise.reject(failure)),
    })
    const host = fakeHost({
      findRepositories: vi.fn(async () => ({
        lookedIn: [],
        repositories: [{ id: 'r1', name: 'gone', where: '~/gone', branch: null, worked: 0 }],
      })),
      grantFound: vi.fn(async () => null),
      grantDropped: vi.fn(async () => null),
    })
    const onProject = vi.fn()
    seenTheTour()
    withServices(<Start onProject={onProject} />, client, host)
    await toTheProject()
    await screen.findByRole('heading', { name: 'Your first project' })
    fireEvent.keyDown(window, { key: 'Enter', metaKey: true })
    expect(await screen.findByText('Tick a repository, or add a folder.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /Choose a folder/ }))
    expect(await screen.findByText('There’s no git repository in empty.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /Choose a folder/ }))
    expect(await screen.findByText('That folder isn’t there any more.')).toBeTruthy()
    const list = screen.getByRole('list', { name: 'Repositories for the project' })
    fireEvent.drop(list, { dataTransfer: { types: ['Files'], files: [new File([], 'notes.txt')] } })
    expect(await screen.findByText('notes.txt isn’t a folder on this computer.')).toBeTruthy()
    // One found but no longer granted says so.
    await userEvent.click(screen.getByRole('checkbox', { name: /gone/ }))
    await userEvent.click(screen.getByRole('button', { name: /Make the project/ }))
    expect(await screen.findByText('Althar couldn’t open gone. Add it with Add a folder.')).toBeTruthy()
    expect(client.openProject).not.toHaveBeenCalled()
    expect(onProject).not.toHaveBeenCalled()
  })

  it('says at once, with no tour, when the runtime cannot answer, and offers no repositories when none were found or the look failed', async () => {
    const { client } = fakeClient({
      listProjects: vi.fn(async () => Promise.reject(new Error('The runtime stopped'))),
      status: vi.fn(async () => Promise.reject(new Error('The runtime stopped'))),
    })
    const host = fakeHost({ pickFolder: vi.fn(async () => null), findRepositories: vi.fn(async () => Promise.reject(new Error('EACCES'))) })
    // The tour not seen: with no projects read, this may be someone's install of long ago, so it isn't greeted as new.
    withServices(<Start onProject={vi.fn()} />, client, host)
    // Said on the agents' step, where no agent could be asked; the project can still be made.
    // Said as a problem, with Check again beside it.
    expect((await screen.findByRole('alert')).textContent).toBe(
      "Althar's runtime didn't answer. If it keeps happening, restart Althar. Check again",
    )
    expect(screen.getByRole('heading', { name: 'Your agents', level: 1 })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Skip' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Back' })).toBeNull()
    // Not "None found." beside it, which nothing found: the error stands there, with Check again.
    expect(screen.queryByText('None found.')).toBeNull()
    expect(screen.getByRole('button', { name: 'Check again' })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Continue without one' }))
    expect(await screen.findByText('None found in the usual places.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /Choose a folder/ }))
    expect(client.readFolder).not.toHaveBeenCalled()
  })

  it('says how each agent is signed in', () => {
    expect(agents.map((agent) => runtimeEntry(agent)).map((entry) => [entry.state, 'account' in entry])).toEqual([
      [RuntimeState.Ready, false],
      [RuntimeState.Ready, true],
      [RuntimeState.SignedOut, false],
    ])
    // One Althar couldn't check says why on its own row, whatever else it holds.
    const problem = "Althar couldn't check Codex. Its log has the details."
    const codex = agents.find((agent) => agent.id === 'codex')
    if (codex === undefined) throw new Error('No Codex in the fixtures')
    expect(runtimeEntry({ ...codex, installed: false, problem })).toEqual({
      id: 'codex',
      name: 'Codex',
      brand: expect.any(String),
      state: RuntimeState.Unchecked,
      why: problem,
    })
  })

  it('gives an agent not on this Mac its way in: a download, which version from whom, or only its maker’s page', () => {
    const codex = agents.find((agent) => agent.id === 'codex')
    if (codex === undefined) throw new Error('No Codex in the fixtures')
    // One with no mark Althar knows, and only its maker's page to install it from.
    const aider = { ...codex, id: 'aider', name: 'Aider', installed: false, guide: 'https://aider.chat/docs/install.html' }
    expect(runtimeEntry(aider)).toEqual({ id: 'aider', name: 'Aider', state: RuntimeState.Missing })
    expect(runtimeEntry({ ...aider, download: { size: '45 MB', installing: true, pinned: null } })).toEqual({
      id: 'aider',
      name: 'Aider',
      state: RuntimeState.Installing,
      download: '45 MB',
    })
    expect(runtimeEntry({ ...aider, problem: 'Althar couldn’t check Aider.' })).toEqual({
      id: 'aider',
      name: 'Aider',
      state: RuntimeState.Unchecked,
      why: 'Althar couldn’t check Aider.',
    })
    // One version from its maker, with no page of its own, after a download that didn't finish.
    const antigravity = {
      ...aider,
      id: 'antigravity',
      name: 'Google Antigravity',
      guide: null,
      download: { size: '330 MB', installing: false, pinned: '1.3.0' },
    }
    expect(runtimeEntry(antigravity, undefined, 'Google couldn’t be reached.')).toEqual({
      id: 'antigravity',
      name: 'Google Antigravity',
      brand: expect.any(String),
      guide: false,
      state: RuntimeState.Missing,
      download: '330 MB',
      pinned: { from: 'Google', version: '1.3.0' },
      failed: 'Google couldn’t be reached.',
    })
    // Here, with no page to open: none offered.
    expect(runtimeEntry({ ...antigravity, installed: true })).toMatchObject({ id: 'antigravity', guide: false })
    // Where Google builds none for this computer: it says so, with nothing to download.
    expect(runtimeEntry({ ...antigravity, download: null, noBuild: true })).toEqual({
      id: 'antigravity',
      name: 'Google Antigravity',
      brand: expect.any(String),
      guide: false,
      state: RuntimeState.Missing,
      noBuild: true,
    })
  })

  it('opens an agent’s page on installing it, where it has one', () => {
    const open = vi.spyOn(window, 'open').mockImplementation(() => null)
    const codex = agents.find((agent) => agent.id === 'codex')
    if (codex === undefined) throw new Error('No Codex in the fixtures')
    const model = {
      status: {
        agents: [
          { ...codex, id: 'junie', guide: 'https://junie.jetbrains.com/' },
          { ...codex, id: 'antigravity', guide: null },
        ],
      },
    } as unknown as StartModel
    for (const id of ['junie', 'antigravity', 'nobody']) openGuide(model, id)
    expect(open.mock.calls).toEqual([['https://junie.jetbrains.com/', '_blank']])
    open.mockRestore()
  })

  it('needs its services', () => {
    function Bare() {
      useServices()
      return null
    }
    vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(() => render(<Bare />)).toThrow('useServices needs a ServicesProvider')
  })
})

it('welcomes an empty remote workspace with what it found there, and goes into New project the way chosen', async () => {
  const { client } = fakeClient({ connection: remoteConnection(), listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
  const host = fakeHost()
  const onNew = vi.fn()
  withServices(<Start onProject={() => {}} onNew={onNew} />, client, foldersOnWorkspace(host, client))
  expect(await screen.findByRole('heading', { name: /^This is / })).not.toBeNull()
  expect(await screen.findByText('Ubuntu 24.04.1 LTS')).not.toBeNull()
  expect(screen.queryByRole('button', { name: /Choose a folder/ })).toBeNull()
  expect(host.pickFolder).not.toHaveBeenCalled()
  expect(host.findRepositories).not.toHaveBeenCalled()
  await userEvent.click(screen.getByRole('button', { name: 'Skip the tour' }))
  expect(await screen.findByText('2 repositories found on this workspace')).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Start empty' }))
  expect(onNew).toHaveBeenCalledOnce()
  expect(draftsOf(client).get()?.way).toBe('new')
})

it('signs an agent in on an empty remote workspace and connects a code host there, each over its welcome, and clones this Mac’s projects there', async () => {
  const linux = onLinuxWorkspace('runner-1')
  const local = {
    live: true,
    list: [
      {
        id: 'p_here',
        name: 'Site',
        ink: 'teal',
        working: 0,
        yours: 0,
        remotes: [{ url: 'https://github.com/acme/site', product: 'github', host: 'github.com', path: 'acme/site' }],
      },
    ],
  }
  const workspaces = {
    ...linux.workspaces,
    overview: vi.fn(async () => ({ ...(await linux.workspaces.overview()), projects: { local } })),
  }
  const signedOut = agents.map((agent) =>
    agent.id === 'claude-code'
      ? { ...agent, signIn: 'signed_out' as const, accounts: [{ ...agent.accounts[0]!, signIn: 'signed_out' as const }] }
      : agent,
  )
  const { client } = fakeClient({
    connection: linux.connection,
    listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })),
    status: vi.fn(async () => ({ apiVersion: API_VERSION, appVersion: '0.2.1', agents: signedOut })),
    listConnections: vi.fn(async () => ({ ...connectionList, connections: [] })),
  })
  const host = { ...fakeHost(), workspaces } as unknown as Host
  const onNew = vi.fn()
  withServices(<Start onProject={() => {}} onNew={onNew} />, client, foldersOnWorkspace(host, client))
  await userEvent.click(await screen.findByRole('button', { name: 'Skip the tour' }))
  // Signed out there: its sign-in opens over the welcome, its ways in first.
  await userEvent.click(await screen.findByRole('button', { name: 'Sign Claude Code in on runner-1' }))
  const signing = await screen.findByRole('dialog', { name: 'Sign Claude Code in on runner-1' })
  expect(within(signing).getAllByRole('button').length).toBeGreaterThan(1)
  await userEvent.keyboard('{Escape}')
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Sign Claude Code in on runner-1' })).toBeNull())
  // No code host there: GitHub is offered, its walk in over the welcome.
  await userEvent.click(screen.getByRole('button', { name: 'Connect GitHub on runner-1' }))
  expect(await screen.findByRole('dialog', { name: 'GitHub' })).not.toBeNull()
  await userEvent.keyboard('{Escape}')
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'GitHub' })).toBeNull())
  // This Mac's projects, cloned there.
  await userEvent.click(screen.getByRole('button', { name: 'From this Mac' }))
  expect(onNew).toHaveBeenCalledOnce()
  expect(draftsOf(client).get()?.way).toBe('clone')
})

it('welcomes a workspace too old to sign its agents in or connect a code host from here with its ways in, and its update for those', async () => {
  const linux = onLinuxWorkspace('runner-1')
  const older = SOCKET_CALLS.filter((call) => call !== 'StartAccountSignIn' && call !== 'ConnectToken')
  const { client } = fakeClient({
    connection: { ...linux.connection, calls: older },
    listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })),
    listConnections: vi.fn(async () => ({ ...connectionList, connections: [] })),
  })
  const onNew = vi.fn()
  withServices(
    <Start onProject={() => {}} onNew={onNew} />,
    client,
    foldersOnWorkspace({ ...fakeHost(), workspaces: linux.workspaces } as Host, client),
  )
  await userEvent.click(await screen.findByRole('button', { name: 'Skip the tour' }))
  expect(await screen.findByText('Update runner-1 to sign its agents in and connect GitHub or GitLab from here.')).not.toBeNull()
  expect(screen.queryByRole('button', { name: /^Sign .* in on runner-1$/ })).toBeNull()
  expect(screen.queryByRole('button', { name: /^Connect .* on runner-1$/ })).toBeNull()
  // What it can do from here still goes in.
  await userEvent.click(screen.getByRole('button', { name: 'Start empty' }))
  expect(onNew).toHaveBeenCalledOnce()
})

it('asks a workspace from before windows made projects there, on a launcher of its own, to update there: its command folded away, and Check again', async () => {
  window.localStorage.clear()
  const { client } = fakeClient({ connection: remoteConnection(null), listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
  // Installed somewhere of its own: its launcher and profile saved for it, as the connection runs them.
  const runner = {
    id: 'h1',
    name: 'runner-1',
    workspaceId: `home_${'1'.repeat(32)}`,
    ssh: { target: 'althar@runner-1', launcher: '/opt/althar/launcher', profile: '/srv/althar' },
  }
  const workspaces = {
    state: async () => ({ current: { kind: 'ssh', workspace: runner }, connection: 'connected' }),
    onState: () => () => {},
    reconnect: vi.fn(async () => {}),
    update: vi.fn(async () => ({ state: 'applied' })),
  }
  const host = fakeHost({ workspaces: workspaces as unknown as Host['workspaces'] })
  const copied = vi.fn(async () => {})
  Object.defineProperty(navigator, 'clipboard', { value: { writeText: copied }, configurable: true })
  withServices(<Start onProject={() => {}} />, client, foldersOnWorkspace(host, client))
  // No tour: the workspace can't say what it is.
  expect(await screen.findByRole('heading', { name: 'Welcome to runner-1' })).not.toBeNull()
  expect(screen.getByText(/runner-1 runs an older Althar. Once it’s updated/)).not.toBeNull()
  expect(screen.queryByRole('list', { name: 'Ways in' })).toBeNull()
  // A launcher of its own may be a source checkout's: the window doesn't run it.
  expect(screen.queryByRole('button', { name: 'Update runner-1' })).toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'How to update it' }))
  expect(await screen.findByText(/If it runs runner-1 from a source checkout, pull and rebuild there instead/)).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Copy the update command' }))
  expect(copied).toHaveBeenCalledWith(`sh '/opt/althar/launcher' update --apply --wait --profile '/srv/althar'`)
  await userEvent.click(screen.getByRole('button', { name: 'Check again' }))
  expect(workspaces.reconnect).toHaveBeenCalledOnce()
  expect(workspaces.update).not.toHaveBeenCalled()
  expect(client.findWorkspaceFolders).not.toHaveBeenCalled()
  expect(client.getMachine).not.toHaveBeenCalled()
})

it('updates an older workspace reached over SSH in one press, each step as it stands, and reconnects onto the ways in', async () => {
  window.localStorage.clear()
  const { client } = fakeClient({ connection: remoteConnection(null), listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
  const runner = { id: 'h1', name: 'runner-1', workspaceId: `home_${'1'.repeat(32)}`, ssh: { target: 'althar@runner-1' } }
  const listeners = new Set<(state: unknown) => void>()
  const tell = (state: unknown) => listeners.forEach((listener) => listener(state))
  let done: (value: unknown) => void = () => {}
  const workspaces = {
    state: async () => ({ current: { kind: 'ssh', workspace: runner }, connection: 'connected' }),
    onState: (listener: (state: unknown) => void) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    reconnect: vi.fn(async () => {}),
    update: vi.fn(() => new Promise((resolve) => (done = resolve))),
  }
  const host = fakeHost({ workspaces: workspaces as unknown as Host['workspaces'] })
  withServices(<Start onProject={() => {}} />, client, foldersOnWorkspace(host, client))
  await userEvent.click(await screen.findByRole('button', { name: 'Update runner-1' }))
  // At once, where the press was.
  expect(screen.getByText('Getting the new release')).not.toBeNull()
  expect(workspaces.update).toHaveBeenCalledOnce()
  expect(screen.queryByRole('button', { name: /yourself/ })).toBeNull()
  // The workspace restarts into it: the window's connection drops meanwhile.
  act(() => tell({ current: { kind: 'ssh', workspace: runner }, connection: 'disconnected', problem: 'The workspace disconnected.' }))
  expect(await screen.findByText('Restarting runner-1')).not.toBeNull()
  act(() => done({ state: 'applied', version: '0.42.0' }))
  await waitFor(() => expect(workspaces.reconnect).toHaveBeenCalledOnce())
  // Reconnected, it opens on the ways in rather than the tour.
  expect(window.localStorage.getItem('althar.homeToured')).toBe('1')
})

it('asks once, at the press, before an update that moves the workspace’s data, and goes only for the release accepted', async () => {
  window.localStorage.clear()
  const { client } = fakeClient({ connection: remoteConnection(null), listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
  const runner = { id: 'h1', name: 'runner-1', workspaceId: `home_${'1'.repeat(32)}`, ssh: { target: 'althar@runner-1' } }
  const workspaces = {
    state: async () => ({ current: { kind: 'ssh', workspace: runner }, connection: 'connected' }),
    onState: () => () => {},
    reconnect: vi.fn(async () => {}),
    updateCheck: vi.fn(async () => ({ from: '0.1.0', to: '0.2.0', change: 'data' })),
    update: vi.fn(() => new Promise(() => {})),
  }
  const host = fakeHost({ workspaces: workspaces as unknown as Host['workspaces'] })
  withServices(<Start onProject={() => {}} />, client, foldersOnWorkspace(host, client))
  await waitFor(() => expect(workspaces.updateCheck).toHaveBeenCalledOnce())
  await userEvent.click(await screen.findByRole('button', { name: 'Update runner-1' }))
  // Asked at once, nothing run yet.
  expect(screen.getByText('Update runner-1 to 0.2.0?')).not.toBeNull()
  expect(screen.getByText('Its data moves to a new format, with a snapshot kept. runner-1 can’t go back to 0.1.0 after.')).not.toBeNull()
  expect(workspaces.update).not.toHaveBeenCalled()
  // Not now: back where it was.
  await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
  expect(workspaces.update).not.toHaveBeenCalled()
  await userEvent.click(screen.getByRole('button', { name: 'Update runner-1' }))
  await userEvent.click(screen.getByRole('button', { name: 'Update' }))
  expect(workspaces.update).toHaveBeenCalledExactlyOnceWith('0.2.0')
  expect(screen.getByText('Getting the new release')).not.toBeNull()
})

it('asks where the update learned only on the press that it moves the workspace’s data', async () => {
  window.localStorage.clear()
  const { client } = fakeClient({ connection: remoteConnection(null), listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
  const runner = { id: 'h1', name: 'runner-1', workspaceId: `home_${'1'.repeat(32)}`, ssh: { target: 'althar@runner-1' } }
  const workspaces = {
    state: async () => ({ current: { kind: 'ssh', workspace: runner }, connection: 'connected' }),
    onState: () => () => {},
    reconnect: vi.fn(async () => {}),
    update: vi
      .fn()
      .mockResolvedValueOnce({ state: 'confirm', check: { from: '0.1.0', to: '0.2.0', change: 'data' } })
      .mockResolvedValueOnce({ state: 'applied', version: '0.2.0' }),
  }
  const host = fakeHost({ workspaces: workspaces as unknown as Host['workspaces'] })
  withServices(<Start onProject={() => {}} />, client, foldersOnWorkspace(host, client))
  await userEvent.click(await screen.findByRole('button', { name: 'Update runner-1' }))
  expect(await screen.findByText('Update runner-1 to 0.2.0?')).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Update' }))
  expect(workspaces.update).toHaveBeenLastCalledWith('0.2.0')
  await waitFor(() => expect(workspaces.reconnect).toHaveBeenCalledOnce())
})

it('offers Reconnect where an update failed after the workspace dropped the window’s connection', async () => {
  window.localStorage.clear()
  const { client } = fakeClient({ connection: remoteConnection(null), listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
  const runner = { id: 'h1', name: 'runner-1', workspaceId: `home_${'1'.repeat(32)}`, ssh: { target: 'althar@runner-1' } }
  const listeners = new Set<(state: unknown) => void>()
  let fail: (error: Error) => void = () => {}
  const workspaces = {
    state: async () => ({ current: { kind: 'ssh', workspace: runner }, connection: 'connected' }),
    onState: (listener: (state: unknown) => void) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    reconnect: vi.fn(async () => {}),
    update: vi.fn(() => new Promise((_, reject) => (fail = reject))),
  }
  const host = fakeHost({ workspaces: workspaces as unknown as Host['workspaces'] })
  withServices(<Start onProject={() => {}} />, client, foldersOnWorkspace(host, client))
  await userEvent.click(await screen.findByRole('button', { name: 'Update runner-1' }))
  act(() => listeners.forEach((listener) => listener({ current: { kind: 'ssh', workspace: runner }, connection: 'disconnected' })))
  act(() => fail(new Error('The new host did not become ready.')))
  await userEvent.click(await screen.findByRole('button', { name: 'Reconnect' }))
  expect(workspaces.reconnect).toHaveBeenCalledOnce()
})

it('says why an older workspace couldn’t update, with Try again and its command folded away', async () => {
  window.localStorage.clear()
  const { client } = fakeClient({ connection: remoteConnection(null), listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
  const runner = { id: 'h1', name: 'runner-1', workspaceId: `home_${'1'.repeat(32)}`, ssh: { target: 'althar@runner-1' } }
  const workspaces = {
    state: async () => ({ current: { kind: 'ssh', workspace: runner }, connection: 'connected' }),
    onState: () => () => {},
    reconnect: vi.fn(async () => {}),
    update: vi.fn(async () => {
      throw new Error("Error invoking remote method 'althar:workspaces-update': Error: There’s no newer Althar for runner-1 yet.")
    }),
  }
  const host = fakeHost({ workspaces: workspaces as unknown as Host['workspaces'] })
  withServices(<Start onProject={() => {}} />, client, foldersOnWorkspace(host, client))
  await userEvent.click(await screen.findByRole('button', { name: 'Update runner-1' }))
  expect(await screen.findByText('There’s no newer Althar for runner-1 yet.')).not.toBeNull()
  expect(screen.getByText('Couldn’t update runner-1')).not.toBeNull()
  // Still connected: nothing to reconnect.
  expect(screen.queryByRole('button', { name: 'Reconnect' })).toBeNull()
  expect(screen.getByRole('button', { name: 'Update it on runner-1 yourself' })).not.toBeNull()
  await userEvent.click(screen.getByRole('button', { name: 'Try again' }))
  expect(workspaces.update).toHaveBeenCalledTimes(2)
  expect(workspaces.reconnect).not.toHaveBeenCalled()
})

it('doesn’t offer an older workspace an update no release would help: says none is out yet, and Check again looks anew', async () => {
  window.localStorage.clear()
  const { client } = fakeClient({ connection: remoteConnection(null), listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
  const runner = { id: 'h1', name: 'runner-1', workspaceId: `home_${'1'.repeat(32)}`, ssh: { target: 'hermes-box' } }
  // The only host release out is 0.1.0, from before projects were made from a window; then 0.2.0 comes out.
  const release = vi.fn().mockResolvedValueOnce({ newest: '0.1.0' }).mockResolvedValueOnce({ newest: '0.2.0' })
  const workspaces = {
    state: async () => ({ current: { kind: 'ssh', workspace: runner }, connection: 'connected' }),
    onState: () => () => {},
    reconnect: vi.fn(async () => {}),
    update: vi.fn(async () => ({ state: 'applied' })),
    release,
  }
  const host = fakeHost({ workspaces: workspaces as unknown as Host['workspaces'] })
  withServices(<Start onProject={() => {}} />, client, foldersOnWorkspace(host, client))
  expect(await screen.findByText('No newer release yet')).not.toBeNull()
  expect(screen.getByText('runner-1 runs an Althar host from before projects could be made from here.')).not.toBeNull()
  expect(screen.getByText('The next Althar host release brings it. Once it’s out, update runner-1 here.')).not.toBeNull()
  expect(screen.queryByRole('button', { name: 'Update runner-1' })).toBeNull()
  expect(screen.queryByRole('button', { name: 'How to update it' })).toBeNull()
  expect(release).toHaveBeenCalledWith(false)
  await userEvent.click(screen.getByRole('button', { name: 'Check again' }))
  // Looked for afresh, past main's few minutes; out now, so it's offered.
  expect(release).toHaveBeenLastCalledWith(true)
  const update = await screen.findByRole('button', { name: 'Update runner-1' })
  // Looking again isn't reconnecting: nothing on the home changed.
  expect(workspaces.reconnect).not.toHaveBeenCalled()
  await userEvent.click(update)
  expect(workspaces.update).toHaveBeenCalledOnce()
})

it('offers the update where the newest release can’t be found out, which says itself how it went', async () => {
  window.localStorage.clear()
  const { client } = fakeClient({ connection: remoteConnection(null), listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })) })
  const runner = { id: 'h1', name: 'runner-1', workspaceId: `home_${'1'.repeat(32)}`, ssh: { target: 'hermes-box' } }
  const workspaces = {
    state: async () => ({ current: { kind: 'ssh', workspace: runner }, connection: 'connected' }),
    onState: () => () => {},
    reconnect: vi.fn(async () => {}),
    update: vi.fn(async () => {
      throw new Error("Error invoking remote method 'althar:workspaces-update': Error: runner-1’s DNS didn’t answer for api.github.com.")
    }),
    release: vi.fn(async () => {
      throw new Error('Couldn’t find out the newest host release.')
    }),
  }
  const host = fakeHost({ workspaces: workspaces as unknown as Host['workspaces'] })
  withServices(<Start onProject={() => {}} />, client, foldersOnWorkspace(host, client))
  await userEvent.click(await screen.findByRole('button', { name: 'Update runner-1' }))
  expect(await screen.findByText('runner-1’s DNS didn’t answer for api.github.com.')).not.toBeNull()
})

it('says it couldn’t look on the home where finding its folders failed, rather than that it found none', async () => {
  window.localStorage.clear()
  const { client } = fakeClient({
    connection: remoteConnection(),
    listProjects: vi.fn(async () => ({ cursor: 0, projects: [] })),
    findWorkspaceFolders: vi.fn(async () => {
      throw new Error('The workspace disconnected.')
    }),
  })
  withServices(<Start onProject={() => {}} />, client, foldersOnWorkspace(fakeHost(), client))
  await userEvent.click(await screen.findByRole('button', { name: 'Skip the tour' }))
  expect(await screen.findByText('Couldn’t look on this workspace just now')).not.toBeNull()
  expect(screen.getByRole('button', { name: 'A folder on this workspace' })).not.toBeNull()
})
