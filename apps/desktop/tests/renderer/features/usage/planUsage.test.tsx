import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider, useSearch } from '@tanstack/react-router'
import { act, fireEvent, render, renderHook, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Client } from '../../../../src/renderer/data/client'
import { API_VERSION } from '@althar/contracts'
import type { ModelRoom, PlanUsage, Status } from '@althar/contracts'

import { PlanGauge } from '@althar/ui/chrome'

import { useSetAgentOff } from '../../../../src/renderer/data/models'
import { type Host, ServicesProvider } from '../../../../src/renderer/data/Services'
import { SettingsPage } from '../../../../src/renderer/features/settings/SettingsPage'
import { useStart } from '../../../../src/renderer/features/start/useStart'
import { TabsFrame } from '../../../../src/renderer/features/tabs/TabsFrame'
import { elapsedOf, limitWords, planOf, roomOf, windowName } from '../../../../src/renderer/features/usage/plan'
import { useShowUnmetered } from '../../../../src/renderer/features/usage/unmetered'
import { waitsWords } from '../../../../src/renderer/shared/models/agents'
import { ModelChoice } from '../../../../src/renderer/shared/models/ModelChoice'
import { clock } from '../../../../src/renderer/shared/words/time'
import { agents, fakeClient, fakeHost, planUsage, project, usageAccount, usual } from '../../../fixtures'
import { servicesFor, withServices } from '../../../render'

/*
 * Plan usage in the window: the gauge after CPU and memory, and its peek, opened by a
 * click or Ctrl or ⌘ U; each model's room in the pickers; and what a step
 * held before its agent ran out says it waits for.
 */

const NOW = new Date('2026-10-15T10:05:00.000Z')
const RESET = '2026-10-15T15:00:00.000Z'
const WEEK = '2026-10-19T09:00:00.000Z'

describe('usage from a provider with no built-in mark', () => {
  const account = () =>
    usageAccount({
      agentId: 'local-agent',
      agentName: 'Local agent',
      plan: 'Local plan',
      windows: [{ kind: 'monthly', label: null, usedPercent: 20, resetsAt: null }],
    })

  it('names monthly and provider-defined windows, and keeps an unknown reset time unknown', () => {
    expect(windowName({ kind: 'monthly', label: null })).toBe('Month')
    expect(windowName({ kind: 'other', label: 'Credits' })).toBe('Credits')
    expect(windowName({ kind: 'other', label: null })).toBe('')
    const row = planOf(planUsage([account()]), NOW).agents[0]
    expect(row).toMatchObject({ id: 'local-agent', name: 'Local agent', left: 80, until: null })
    expect(row).not.toHaveProperty('brand')
    expect(row?.accounts[0]?.windows[0]).toMatchObject({ label: 'Month', until: null })
    const room: ModelRoom = {
      agentId: 'local-agent',
      model: 'large',
      accountId: 'acc',
      accountName: 'main',
      several: false,
      leftPercent: 80,
      resetsAt: null,
      kind: 'monthly',
      label: null,
    }
    expect(roomOf({ id: 'local-agent:large' }, [room], planUsage([account()]), NOW)).toEqual({ left: 80, until: null, account: null })
  })

  it('keeps an unread plan connected, a signed-out one stopped, and an expired reading unnumbered', () => {
    const unread = { ...account(), windows: [], noReading: 'Not published yet.' }
    const connected = planOf(planUsage([unread]), NOW).agents[0]
    expect(connected).toMatchObject({ connected: 'Connected', left: 0 })
    expect(connected).not.toHaveProperty('brand')
    const signedOut = { ...account(), fault: { kind: 'sign_in_again' as const, message: 'Sign in again.' } }
    const stopped = planOf(planUsage([signedOut]), NOW).agents[0]
    expect(stopped).toMatchObject({ stopped: 'Signed out', signIn: true })
    expect(stopped).not.toHaveProperty('brand')
    const other = { ...unread, accountId: 'another' }
    expect(planOf(planUsage([signedOut, other]), NOW).agents[0]).toMatchObject({ connected: 'Connected' })
    const reset = planOf(planUsage([{ ...unread, resetSince: true }]), NOW).agents[0]
    expect(reset).toMatchObject({ unread: 'Reset since last check' })
    expect(reset).not.toHaveProperty('brand')
  })
})

// The window reads its windows at NOW, as the plan's own tests do: a window past its reset is no longer shown.
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'], now: NOW })
})
afterEach(() => {
  vi.useRealTimers()
})

const codexWork = usageAccount()
const codexSide = usageAccount({
  accountId: 'acc_codex_side',
  accountName: 'side',
  windows: [
    { kind: 'five_hour', label: null, usedPercent: 21, resetsAt: RESET },
    { kind: 'weekly', label: null, usedPercent: 50, resetsAt: '2026-10-19T09:00:00.000Z' },
  ],
})
const claude = usageAccount({
  agentId: 'claude-code',
  agentName: 'Claude Code',
  accountId: 'acc_claude',
  accountName: 'personal',
  source: 'endpoint',
  windows: [
    { kind: 'five_hour', label: null, usedPercent: 97, resetsAt: RESET },
    { kind: 'weekly', label: 'Opus', usedPercent: 99, resetsAt: '2026-10-19T09:00:00.000Z' },
  ],
})
const copilot = usageAccount({
  agentId: 'copilot',
  agentName: 'GitHub Copilot',
  accountId: 'acc_copilot',
  accountName: 'me',
  source: null,
  observedAt: null,
  plan: null,
  windows: [],
  noReading: 'Copilot shares no plan usage with other apps.',
})
/** Claude Code with its five hours nearly out until RESET, and 60% of its week left. */
const claudeBoth = usageAccount({
  agentId: 'claude-code',
  agentName: 'Claude Code',
  accountId: 'acc_claude',
  accountName: 'personal',
  source: 'acp_extension',
  windows: [
    { kind: 'five_hour', label: null, usedPercent: 97, resetsAt: RESET },
    { kind: 'weekly', label: null, usedPercent: 40, resetsAt: WEEK },
  ],
})
const claudeKey = usageAccount({
  agentId: 'claude-code',
  agentName: 'Claude Code',
  accountId: 'acc_claude_key',
  accountName: 'gateway',
  paidBy: 'key',
  source: null,
  observedAt: null,
  plan: null,
  windows: [],
})

describe('what the window says of a plan', () => {
  it('names a window as a row does and as a sentence does', () => {
    expect(windowName({ kind: 'five_hour', label: null })).toBe('5 hours')
    expect(windowName({ kind: 'weekly', label: 'Opus' })).toBe('Opus week')
    expect(windowName({ kind: 'other', label: 'Extra usage' })).toBe('Extra usage')
    expect(limitWords({ kind: 'weekly', label: 'Opus' })).toBe('weekly Opus limit')
    expect(limitWords({ kind: 'five_hour', label: null })).toBe('five-hour limit')
  })

  it('gives an agent the room of its account with the most, least room first', () => {
    const { agents: read } = planOf(planUsage([codexWork, codexSide, claude, copilot]), NOW)
    expect(read.map((agent) => [agent.name, agent.left, agent.account])).toEqual([
      ['Claude Code', 3, null],
      // Work has 40% of its five hours, Side 50% of its week: work goes to Side.
      ['Codex', 50, 'side'],
    ])
    expect(read[1]?.limit).toBe('weekly limit')
    // Opened, the account work goes to first, then the rest tightest first, each named where there are several.
    expect(read[1]?.accounts.map((account) => account.name)).toEqual(['side', 'work'])
    // A model's own window is in the detail, not the agent's figure.
    expect(read[0]?.accounts[0]?.windows.map((window) => [window.label, window.left])).toEqual([
      ['5 hours', 3],
      ['Opus week', 1],
    ])
  })

  it('gives an agent the room of an account that can run, keeping one signed out with its last numbers in the detail', () => {
    const signedOut = usageAccount({
      accountId: 'acc_codex_side',
      accountName: 'side',
      windows: [{ kind: 'five_hour', label: null, usedPercent: 20, resetsAt: RESET }],
      fault: { kind: 'sign_in_again', message: 'Signed out. Sign in again to read usage.' },
    })
    const work = usageAccount({ windows: [{ kind: 'five_hour', label: null, usedPercent: 97, resetsAt: RESET }] })
    const [codex] = planOf(planUsage([work, signedOut]), NOW).agents
    // Side's saved 80% runs nothing: new work starts on Work, at 3%.
    expect([codex?.left, codex?.account]).toEqual([3, 'work'])
    // Side last, said signed out, so the peek gives its card its own Sign in.
    expect(codex?.accounts.map((account) => [account.name, account.signedOut])).toEqual([
      ['work', undefined],
      ['side', true],
    ])
    // With every account signed out, it has no room: it says why in place of a figure, after every agent that can run,
    // its last numbers kept in the detail.
    const claude = usageAccount({
      agentId: 'claude-code',
      agentName: 'Claude Code',
      accountId: 'acc_claude',
      windows: [{ kind: 'five_hour', label: null, usedPercent: 99, resetsAt: RESET }],
    })
    const {
      agents: [first, out],
    } = planOf(planUsage([signedOut, claude]), NOW)
    expect([first?.name, first?.left, first?.stopped]).toEqual(['Claude Code', 1, undefined])
    expect([out?.name, out?.stopped]).toEqual(['Codex', 'Signed out'])
    expect(out?.accounts[0]?.windows[0]?.left).toBe(80)
    expect(out?.accounts[0]?.fault).toBe('Signed out. Sign in again to read usage.')
    // Nor does a picker give its own default model the saved 80%.
    expect(roomOf({ id: 'codex:' }, [], planUsage([signedOut]), NOW)).toBeUndefined()
  })

  it('shows OpenCode Go as its plan: read like any other, connected where nothing reads it, and signed in again from its row', () => {
    const goWindows = [
      { kind: 'five_hour' as const, label: null, usedPercent: 9, resetsAt: RESET },
      { kind: 'weekly' as const, label: null, usedPercent: 42, resetsAt: WEEK },
    ]
    const go = usageAccount({
      agentId: 'opencode',
      agentName: 'OpenCode',
      accountId: 'acc_opencode',
      plan: 'OpenCode Go',
      source: 'agent',
      windows: goWindows,
    })
    const [read] = planOf(planUsage([go]), NOW).agents
    expect([read?.name, read?.left, read?.limit]).toEqual(['OpenCode Go', 58, 'weekly limit'])
    const why = 'OpenCode reads Go’s usage only through an OpenCode Console sign-in, and this account has none.'
    const connected = { ...go, source: null, observedAt: null, windows: [], noReading: why }
    const [unread] = planOf(planUsage([connected, claudeBoth]), NOW).agents.toReversed()
    expect([unread?.name, unread?.connected, unread?.stopped, unread?.accounts[0]?.noReading]).toEqual([
      'OpenCode Go',
      'Connected',
      undefined,
      why,
    ])
    // Connected but unread, after the agents with a figure, and never the one that counts.
    expect(planOf(planUsage([connected, claudeBoth]), NOW).agents[0]?.name).toBe('Claude Code')
    const refused = { ...connected, fault: { kind: 'sign_in_again' as const, message: 'OpenCode Go needs signing in again.' } }
    expect(planOf(planUsage([refused]), NOW).agents[0]).toMatchObject({ name: 'OpenCode Go', stopped: 'Signed out', signIn: true })
    // Refused with numbers read: kept in the detail, its row signed in again the same way.
    expect(planOf(planUsage([{ ...go, fault: refused.fault }]), NOW).agents[0]).toMatchObject({ stopped: 'Signed out', signIn: true })
    // A plan that reports nothing and names no plan of its agent's own (Copilot) still has no row.
    expect(planOf(planUsage([copilot]), NOW).agents).toEqual([])
  })

  it('shows Copilot CLI’s premium requests as its month, under its mark, and no row where they couldn’t be read, as before', () => {
    const month = usageAccount({
      ...copilot,
      agentName: 'GitHub Copilot CLI',
      source: 'agent',
      observedAt: '2026-10-15T10:00:00.000Z',
      noReading: null,
      windows: [{ kind: 'monthly', label: null, usedPercent: 40, resetsAt: '2026-11-01T00:00:00.000Z' }],
    })
    const [row] = planOf(planUsage([month, claudeBoth]), NOW).agents.toReversed()
    expect(row).toMatchObject({ id: 'copilot', name: 'GitHub Copilot CLI', brand: 'github-copilot', left: 60, limit: 'monthly limit' })
    expect(row?.accounts[0]?.windows).toMatchObject([{ id: 'monthly', label: 'Month', left: 60 }])
    // Its server couldn't say: it says nothing in the bar, as before Althar asked it.
    expect(planOf(planUsage([copilot, claudeBoth]), NOW).agents.map((agent) => agent.id)).toEqual(['claude-code'])
  })

  it('shows OpenCode Go connected where an old account’s key was refused and a new account’s works, and where its first read failed', () => {
    const goWindows = [{ kind: 'weekly' as const, label: null, usedPercent: 42, resetsAt: WEEK }]
    const again = { kind: 'sign_in_again' as const, message: 'OpenCode Go needs signing in again.' }
    // Personal: Go read through its Console sign-in, its expired key refused. Account 2: a fresh Go key, nothing reads it.
    const personal = usageAccount({
      agentId: 'opencode',
      agentName: 'OpenCode',
      accountId: 'acc_personal',
      accountName: 'Personal',
      plan: 'OpenCode Go',
      source: 'agent',
      windows: goWindows,
      fault: again,
    })
    const why = 'OpenCode reads Go’s usage only through an OpenCode Console sign-in, and this account has none.'
    const fresh = usageAccount({
      agentId: 'opencode',
      agentName: 'OpenCode',
      accountId: 'acc_fresh',
      accountName: 'Account 2',
      plan: 'OpenCode Go',
      source: null,
      observedAt: null,
      windows: [],
      noReading: why,
    })
    const [both] = planOf(planUsage([personal, fresh]), NOW).agents
    expect(both).toMatchObject({ name: 'OpenCode Go', connected: 'Connected' })
    expect(both?.stopped).toBeUndefined()
    expect(both?.signIn).toBeUndefined()
    // Each account says how it stands in the detail, the one signed out last.
    expect(both?.accounts.map((account) => [account.name, account.noReading ?? account.fault, account.signedOut])).toEqual([
      ['Account 2', why, undefined],
      ['Personal', 'OpenCode Go needs signing in again.', true],
    ])
    // Account 2 refused too: nothing runs, so the row signs Go in again.
    expect(planOf(planUsage([personal, { ...fresh, fault: again }]), NOW).agents[0]).toMatchObject({ stopped: 'Signed out', signIn: true })
    // A first read that failed, with Go's key there: connected, and why it has no numbers.
    const timedOut = 'OpenCode couldn’t read Go’s usage: timed out.'
    const failed = { ...fresh, fault: { kind: 'unreachable' as const, message: timedOut }, noReading: timedOut }
    expect(planOf(planUsage([failed]), NOW).agents[0]).toMatchObject({
      name: 'OpenCode Go',
      connected: 'Connected',
      unmetered: true,
      accounts: [{ fault: null, noReading: timedOut }],
    })
  })

  it('gives OpenCode Go’s models Go’s room in the pickers, and says nothing for OpenCode’s per-use ones', () => {
    const connected = usageAccount({
      agentId: 'opencode',
      agentName: 'OpenCode',
      accountId: 'acc_opencode',
      plan: 'OpenCode Go',
      source: null,
      observedAt: null,
      windows: [],
      noReading: 'OpenCode reads Go’s usage only through an OpenCode Console sign-in, and this account has none.',
    })
    expect(roomOf({ id: 'opencode:opencode-go/glm-5.3' }, [], planUsage([connected]), NOW)).toBeNull()
    expect(roomOf({ id: 'opencode:opencode/deepseek-v4.1-flash' }, [], planUsage([connected]), NOW)).toBeUndefined()
    // OpenCode's own default may be Zen's as well as Go's: nothing said of it, though Go is read.
    const read = {
      ...connected,
      source: 'agent' as const,
      observedAt: NOW.toISOString(),
      noReading: null,
      windows: [{ kind: 'weekly' as const, label: null, usedPercent: 42, resetsAt: WEEK }],
    }
    expect(roomOf({ id: 'opencode:' }, [], planUsage([read]), NOW)).toBeUndefined()
  })

  it('hides the signed-in agents nothing reads until asked, never those signed out, and keeps what was chosen', () => {
    const unread = planOf(planUsage([{ ...copilot, signedIn: true }, claudeBoth]), NOW).agents
    expect(unread.map((agent) => [agent.id, agent.unmetered, agent.connected])).toEqual([
      ['claude-code', undefined, undefined],
      ['copilot', true, 'Connected'],
    ])
    // Not known to be signed in, or on a key: nothing to show, asked for or not.
    expect(planOf(planUsage([copilot, { ...claudeKey, signedIn: true }]), NOW).agents).toEqual([])
    const Bar = () => {
      const [show, setShow] = useShowUnmetered()
      return <PlanGauge agents={unread} defaultOpen showUnmetered={show} onShowUnmeteredChange={setShow} />
    }
    const first = render(<Bar />)
    expect(screen.queryByText('GitHub Copilot')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Show 1 without usage' }))
    expect(screen.getByText('GitHub Copilot')).toBeTruthy()
    first.unmount()
    render(<Bar />)
    expect(screen.getByText('GitHub Copilot')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Hide those without usage' }))
    expect(screen.queryByText('GitHub Copilot')).toBeNull()
  })

  it('signs OpenCode Go in again from its row, in Settings, with its sign-in started', async () => {
    const refused = usageAccount({
      agentId: 'opencode',
      agentName: 'OpenCode',
      accountId: 'acc_opencode',
      plan: 'OpenCode Go',
      source: null,
      observedAt: null,
      windows: [],
      noReading: 'OpenCode reads Go’s usage only through an OpenCode Console sign-in, and this account has none.',
      fault: { kind: 'sign_in_again', message: 'OpenCode Go needs signing in again.' },
    })
    const signIn = vi.fn()
    render(<PlanGauge agents={planOf(planUsage([refused]), NOW).agents} defaultOpen onSignIn={signIn} />)
    fireEvent.click(screen.getByRole('button', { name: 'Sign in again' }))
    expect(signIn).toHaveBeenCalledWith('opencode')
  })

  it('signs one account in again from its card, in Settings, where the agent still runs on another', () => {
    const work = usageAccount({ windows: [{ kind: 'five_hour', label: null, usedPercent: 40, resetsAt: RESET }] })
    const side = usageAccount({
      accountId: 'acc_codex_side',
      accountName: 'side',
      windows: [{ kind: 'weekly', label: null, usedPercent: 20, resetsAt: WEEK }],
      fault: { kind: 'sign_in_again', message: 'Signed out. Sign in again to read usage.' },
    })
    const signIn = vi.fn()
    render(<PlanGauge agents={planOf(planUsage([side, work]), NOW).agents} defaultOpen onSignIn={signIn} />)
    // The row has a figure, from Work: no Sign in again beside it.
    expect(screen.queryByRole('button', { name: 'Sign in again' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: /^Codex/ }))
    const card = within(screen.getByRole('group', { name: 'side' }))
    expect(card.getByRole('alert').textContent).toContain('side Signed out')
    expect(within(screen.getByRole('group', { name: 'work' })).queryByRole('alert')).toBeNull()
    fireEvent.click(card.getByRole('button', { name: 'Sign in' }))
    expect(signIn).toHaveBeenCalledWith('codex', 'acc_codex_side')
  })

  it('keeps an account every window of which has reset since, beside one still read, and runs on one signed in', () => {
    const SIGNED_OUT = { kind: 'sign_in_again' as const, message: 'Signed out. Sign in again to read usage.' }
    const MONTH = '2026-10-15T09:00:00.000Z'
    // Plus read now; Main signed out, its month sent apart as reset: Main stays, with its card's own Sign in.
    const plus = usageAccount({ accountName: 'Plus', windows: [{ kind: 'five_hour', label: null, usedPercent: 39, resetsAt: RESET }] })
    const main = usageAccount({
      accountId: 'acc_codex_main',
      accountName: 'Main',
      windows: [],
      resetWindows: [{ kind: 'monthly', label: null, usedPercent: 19, resetsAt: MONTH }],
      fault: SIGNED_OUT,
    })
    const [codex] = planOf(planUsage([plus, main]), NOW).agents
    expect(codex).toMatchObject({ left: 61, account: 'Plus' })
    expect(codex?.accounts.map((one) => [one.name, one.signedOut, one.windows.map((window) => [window.label, window.unread])])).toEqual([
      ['Plus', undefined, [['5 hours', undefined]]],
      ['Main', true, [['Month', true]]],
    ])
    // Its only reading from an account signed out, the other signed in but reset since: work can start there, so it isn't
    // signed out, only not checked since reset.
    const reset = { ...plus, windows: [], resetWindows: plus.windows, resetSince: true }
    const out = { ...main, windows: [{ kind: 'weekly' as const, label: null, usedPercent: 30, resetsAt: WEEK }], resetWindows: [] }
    const [agent] = planOf(planUsage([reset, out]), NOW).agents
    expect([agent?.unread, agent?.stopped, agent?.signIn]).toEqual(['Reset since last check', undefined, undefined])
    expect(agent?.accounts.map((one) => [one.name, one.signedOut])).toEqual([
      ['Plus', undefined],
      ['Main', true],
    ])
    // Both signed out: then it is.
    expect(planOf(planUsage([{ ...reset, fault: SIGNED_OUT }, out]), NOW).agents[0]).toMatchObject({ stopped: 'Signed out', signIn: true })
  })

  it('says why an account wasn’t read again over the rows the runtime sends as reset, and keeps a signed-out one’s card', () => {
    const after = new Date('2026-10-20T00:00:00.000Z')
    const expired = { kind: 'expired' as const, message: 'Sign-in expired. Claude Code renews it on its next run.' }
    // As the runtime sends it once every window has reset: none current, each apart as reset, and the fault.
    const claudeReset = { ...claudeBoth, windows: [], resetWindows: claudeBoth.windows, resetSince: true, fault: expired }
    const plus = usageAccount({
      accountName: 'Plus',
      windows: [{ kind: 'weekly', label: null, usedPercent: 30, resetsAt: '2026-10-25T00:00:00.000Z' }],
    })
    const main = usageAccount({
      accountId: 'acc_codex_main',
      accountName: 'Main',
      windows: [],
      resetWindows: [{ kind: 'weekly', label: null, usedPercent: 10, resetsAt: WEEK }],
      resetSince: true,
      fault: { kind: 'sign_in_again', message: 'Signed out. Sign in again to read usage.' },
    })
    render(<PlanGauge agents={planOf(planUsage([claudeReset, plus, main]), after).agents} defaultOpen onSignIn={vi.fn()} />)
    fireEvent.click(screen.getByRole('button', { name: /^Claude Code/ }))
    expect(screen.getByText(expired.message)).toBeTruthy()
    expect(screen.getAllByText(/, not checked since$/).length).toBe(2)
    fireEvent.click(screen.getByRole('button', { name: /^Codex/ }))
    const card = within(screen.getByRole('group', { name: 'Main' }))
    expect(card.getByRole('alert').textContent).toContain('Main Signed out')
    expect(card.getByText(/, not checked since$/)).toBeTruthy()
    expect(card.getByRole('button', { name: 'Sign in' })).toBeTruthy()
  })

  it('shows no room in the bar for an agent whose only account is signed out', async () => {
    const signedOut = usageAccount({
      windows: [{ kind: 'five_hour', label: null, usedPercent: 20, resetsAt: RESET }],
      fault: { kind: 'sign_in_again', message: 'Signed out. Sign in again to read usage.' },
    })
    const plan = planOf(planUsage([signedOut]), NOW)
    render(<PlanGauge agents={plan.agents} defaultOpen />)
    expect(screen.getByRole('button', { name: 'Plan usage: Codex can’t start work' })).toBeTruthy()
    expect(screen.queryByText('Codex can’t start work')).toBeNull()
    expect(screen.queryByText('Plenty left')).toBeNull()
    expect(screen.queryByText('80% left')).toBeNull()
  })

  it('keeps an account whose sign-in ended for its Sign in, with none of its numbers, and leaves out one never read', () => {
    const fault = { kind: 'sign_in_again' as const, message: 'Signed out. Sign in again to read usage.' }
    const gone = usageAccount({ source: null, observedAt: null, plan: null, windows: [], fault, lapsed: true })
    const [codex] = planOf(planUsage([gone]), NOW).agents
    expect(codex).toMatchObject({ stopped: 'Signed out', signIn: true, accounts: [{ windows: [], age: null }] })
    expect(planOf(planUsage([{ ...gone, lapsed: undefined }]), NOW).agents).toEqual([])
    render(<PlanGauge agents={planOf(planUsage([gone]), NOW).agents} defaultOpen onSignIn={vi.fn()} />)
    fireEvent.click(screen.getByRole('button', { name: /^Codex/ }))
    expect(screen.getByText('Sign in again to see its usage.')).toBeTruthy()
    // Beside one still signed in, it has its card, last.
    const both = planOf(planUsage([gone, codexSide]), NOW).agents[0]
    expect([both?.stopped, both?.accounts.map((one) => [one.name, one.signedOut])]).toEqual([
      undefined,
      [
        ['side', undefined],
        ['work', true],
      ],
    ])
  })

  describe('an account a turn found out of usage', () => {
    const DAYS = '2026-10-19T09:00:00.000Z'
    const key = usageAccount({
      agentId: 'opencode',
      agentName: 'OpenCode',
      accountId: 'acc_opencode',
      paidBy: 'key',
      source: null,
      observedAt: null,
      plan: null,
      windows: [],
    })

    it('is out until its reset, though nothing reads its usage, and gone from the bar by the window’s own clock after', () => {
      const out = { ...key, limit: { resetsAt: DAYS, checksAt: DAYS } }
      const [agent] = planOf(planUsage([out]), NOW).agents
      expect(agent).toMatchObject({ name: 'OpenCode', left: 0, limit: 'usage limit', until: clock(DAYS, NOW) })
      expect(agent?.stopped ?? agent?.connected ?? agent?.unread).toBeUndefined()
      expect(agent?.accounts[0]?.windows[0]?.resetsTitle).toBe(`Out of usage. Resets ${clock(DAYS, NOW)}, in 3d 22h.`)
      expect(planOf(planUsage([out]), new Date('2026-10-19T09:00:01.000Z')).agents).toEqual([])
      // Not out, a key has no row at all, as before.
      expect(planOf(planUsage([key]), NOW).agents).toEqual([])
    })

    it('says that no reset is known, and when it is tried again, never as its reset', () => {
      const again = '2026-10-15T11:05:00.000Z'
      const [agent] = planOf(planUsage([{ ...key, limit: { resetsAt: null, checksAt: again } }]), NOW).agents
      expect(agent).toMatchObject({ left: 0, limit: 'usage limit, no reset time', until: null })
      expect(agent?.accounts[0]?.windows[0]?.resetsTitle).toBe(
        `Out of usage, with no reset time given. It’s tried again at ${clock(again, NOW)}.`,
      )
    })

    it('is out over a reading from before that had room, and says nothing twice where its window shows it', () => {
      const [before] = planOf(planUsage([{ ...codexWork, limit: { resetsAt: DAYS, checksAt: DAYS } }]), NOW).agents
      expect([before?.left, before?.limit, before?.accounts[0]?.windows.length]).toEqual([0, 'usage limit', codexWork.windows.length + 1])
      const full = usageAccount({ windows: [{ kind: 'five_hour', label: null, usedPercent: 100, resetsAt: RESET }] })
      const [shown] = planOf(planUsage([{ ...full, limit: { resetsAt: RESET, checksAt: RESET } }]), NOW).agents
      expect([shown?.left, shown?.limit, shown?.accounts[0]?.windows.length]).toEqual([0, 'five-hour limit', 1])
    })

    it('is out until what ran out resets, whatever another window says of its own', () => {
      const limit = { resetsAt: DAYS, checksAt: DAYS }
      const five = { kind: 'five_hour', label: null, resetsAt: RESET } as const
      // A shorter window used up until earlier, one with a little left, and one a plan works on past: none is what ran out.
      for (const usedPercent of [100, 99.6]) {
        const [agent] = planOf(planUsage([usageAccount({ windows: [{ ...five, usedPercent }], limit })]), NOW).agents
        expect(agent).toMatchObject({ left: 0, limit: 'usage limit', until: clock(DAYS, NOW) })
        expect(agent?.accounts[0]?.windows.map((one) => [one.label, one.quiet])).toEqual([
          ['Limit', false],
          ['5 hours', true],
        ])
      }
      // The window that is what ran out says it, though another, nearly used, comes back sooner.
      const week = { kind: 'weekly', label: null, usedPercent: 100, resetsAt: DAYS } as const
      const [shown] = planOf(planUsage([usageAccount({ windows: [{ ...five, usedPercent: 99.6 }, week], limit })]), NOW).agents
      expect(shown).toMatchObject({ left: 0, limit: 'weekly limit', until: clock(DAYS, NOW) })
      expect(shown?.accounts[0]?.windows.map((one) => one.label)).toEqual(['5 hours', 'Week'])
    })

    it('says which provider through it ran out, and leaves the plan beside it as it is', () => {
      const chatGpt = { provider: 'ChatGPT', resetsAt: DAYS, checksAt: DAYS }
      const go = { ...key, paidBy: 'plan' as const, plan: 'OpenCode Go', source: 'agent' as const, observedAt: NOW.toISOString() }
      const windows = [{ kind: 'weekly' as const, label: null, usedPercent: 42, resetsAt: DAYS }]
      const [row] = planOf(planUsage([{ ...go, windows, otherLimits: [chatGpt] }]), NOW).agents
      expect([row?.name, row?.left, row?.unmetered]).toEqual(['OpenCode Go', 58, undefined])
      expect(row?.accounts[0]?.windows.map((one) => [one.label, one.left, one.resets])).toEqual([
        ['ChatGPT', 0, 'in 3d 22h'],
        ['Week', 58, 'in 3d 22h'],
      ])
      // With nothing read of the account it still has a row to say so, until it is back.
      const alone = { ...key, otherLimits: [{ ...chatGpt, resetsAt: null }] }
      const [connected] = planOf(planUsage([alone]), NOW).agents
      expect(connected).toMatchObject({ connected: 'Connected', unmetered: true })
      expect(connected?.accounts[0]?.windows[0]?.resetsTitle).toContain('ChatGPT is out of usage, with no reset time given.')
      expect(planOf(planUsage([alone]), new Date('2026-10-19T09:00:01.000Z')).agents).toEqual([])
    })

    it('leaves the figure to the agent’s account with room, and never says an agent is out that another account can run', () => {
      const work = { ...codexWork, limit: { resetsAt: DAYS, checksAt: DAYS } }
      const [codex] = planOf(planUsage([work, codexSide]), NOW).agents
      expect([codex?.left, codex?.account]).toEqual([50, 'side'])
      expect(codex?.accounts.map((one) => [one.name, one.windows.every((window) => window.id !== 'limit')])).toEqual([
        ['side', true],
        ['work', false],
      ])
      const other = { ...key, accountId: 'acc_other', accountName: 'Other' }
      const [open] = planOf(planUsage([{ ...key, limit: { resetsAt: DAYS, checksAt: DAYS } }, other]), NOW).agents
      expect(open).toMatchObject({ connected: 'Connected' })
      expect(open?.accounts.map((one) => one.id)).toEqual(['acc_opencode'])
    })
  })

  it('says how old numbers are only once they are old, and why a read failed that the person can act on', () => {
    const old = usageAccount({
      observedAt: '2026-10-15T08:00:00.000Z',
      fault: { kind: 'expired', message: 'Sign-in expired. Claude Code renews it on its next run.' },
    })
    const [account] = planOf(planUsage([old]), NOW).agents[0]?.accounts ?? []
    expect(account?.age).toBe('Last read 2h ago')
    expect(account?.fault).toBe('Sign-in expired. Claude Code renews it on its next run.')
    expect(planOf(planUsage([codexWork]), new Date('2026-10-15T10:10:00.000Z')).agents[0]?.accounts[0]?.age).toBeNull()
  })

  it('says a read that must wait in its short line, with the saved numbers drawn stale and how old they are', () => {
    const waiting = usageAccount({
      observedAt: '2026-10-15T09:50:00.000Z',
      fault: { kind: 'unreachable', message: 'Rate limited. Tries again later.' },
    })
    const [account] = planOf(planUsage([waiting]), new Date('2026-10-15T10:00:00.000Z')).agents[0]?.accounts ?? []
    expect(account?.fault).toBe('Rate limited. Tries again later.')
    expect(account?.age).toBe('Last read 10m ago')
    expect(account?.stale).toBe(true)
    expect(account?.windows.length).toBeGreaterThan(0)
    // Old numbers set against now's clock would mislead: no tick on a stale bar.
    expect(account?.windows.every((window) => window.elapsed === undefined)).toBe(true)
  })

  it('says once, for the agent, what every one of its accounts failed with alike', () => {
    const expired = { kind: 'sign_in_again' as const, message: 'Signed out. Sign in again to read usage.' }
    const main = usageAccount({ accountName: 'Main', observedAt: '2026-10-15T09:45:00.000Z', fault: expired })
    const pro = usageAccount({ accountId: 'acc_codex_pro', accountName: 'Pro', observedAt: '2026-10-15T09:45:00.000Z', fault: expired })
    const agent = planOf(planUsage([main, pro]), NOW).agents[0]
    expect(agent).toMatchObject({ stopped: 'Signed out', signIn: true, fault: expired.message })
    expect(agent?.accounts.map((one) => [one.name, one.fault, one.age, one.stale])).toEqual([
      ['Main', null, 'Last read 20m ago', true],
      ['Pro', null, 'Last read 20m ago', true],
    ])
    // Failed differently, each says its own.
    const other = { ...pro, fault: { kind: 'unreachable' as const, message: 'No reply. Tries again soon.' } }
    const apart = planOf(planUsage([main, other]), NOW).agents[0]
    expect(apart?.fault).toBeUndefined()
    expect(apart?.accounts.map((one) => one.fault).toSorted()).toEqual(['No reply. Tries again soon.', expired.message])
  })

  it('leaves out an account that is waiting with no numbers yet', () => {
    const none = usageAccount({
      observedAt: null,
      windows: [],
      fault: { kind: 'unreachable', message: 'Rate limited. Tries again later.' },
    })
    expect(planOf(planUsage([none]), NOW).agents).toEqual([])
  })

  it('gives a model the runtime’s room, an agent’s own default the agent’s, and says when its plan isn’t read', () => {
    const rooms: ReadonlyArray<ModelRoom> = [
      {
        agentId: 'claude-code',
        model: 'opus',
        accountId: 'acc_claude',
        accountName: 'personal',
        several: false,
        leftPercent: 1,
        resetsAt: '2026-10-19T09:00:00.000Z',
        kind: 'weekly',
        label: 'Opus',
      },
      {
        agentId: 'codex',
        model: 'gpt-5.2',
        accountId: 'acc_codex_side',
        accountName: 'side',
        several: true,
        leftPercent: 50,
        resetsAt: RESET,
        kind: 'weekly',
        label: null,
      },
    ]
    const usage = planUsage([codexWork, codexSide, claude, copilot, claudeKey])
    expect(roomOf({ id: 'claude-code:opus' }, rooms, usage, NOW)).toEqual({
      left: 1,
      until: clock('2026-10-19T09:00:00.000Z', NOW),
      account: null,
    })
    expect(roomOf({ id: 'codex:gpt-5.2' }, rooms, usage, NOW)).toEqual({ left: 50, until: clock(RESET, NOW), account: 'side' })
    expect(roomOf({ id: 'claude-code:' }, rooms, usage, NOW)).toEqual({ left: 3, until: clock(RESET, NOW), account: null })
    expect(roomOf({ id: 'copilot:gpt-5' }, rooms, usage, NOW)).toBeNull()
    // Nothing to say of an agent with no plan here.
    expect(roomOf({ id: 'gemini-cli:gemini-3-pro' }, rooms, usage, NOW)).toBeUndefined()
  })

  it('marks how far through its window now is, only where the window’s length and reset are known', () => {
    const window = (kind: 'five_hour' | 'weekly' | 'monthly' | 'other', resetsAt: string | null) => ({
      kind,
      label: null,
      usedPercent: 10,
      resetsAt,
    })
    // Ends 15:00 and began 10:00: five minutes in is 2%.
    expect(elapsedOf(window('five_hour', RESET), NOW)).toBe(2)
    expect(elapsedOf(window('weekly', '2026-10-18T22:05:00.000Z'), NOW)).toBe(50)
    expect(elapsedOf(window('monthly', '2026-11-15T10:05:00.000Z'), NOW)).toBe(0)
    // The month before a 31st has no 31st: 31 May starts on 30 April, and 31 March on 28 February, not in the reset's own month.
    expect(elapsedOf(window('monthly', '2026-05-31T10:05:00.000Z'), new Date('2026-05-15T10:05:00.000Z'))).toBe(48)
    expect(elapsedOf(window('monthly', '2026-03-31T10:05:00.000Z'), new Date('2026-03-01T10:05:00.000Z'))).toBe(3)
    expect(elapsedOf(window('weekly', null), NOW)).toBeUndefined()
    expect(elapsedOf(window('other', WEEK), NOW)).toBeUndefined()
    // Not begun yet by that length, or already over: nothing to mark.
    expect(elapsedOf(window('five_hour', '2026-10-16T15:00:00.000Z'), NOW)).toBeUndefined()
    expect(elapsedOf(window('five_hour', '2026-10-15T09:00:00.000Z'), NOW)).toBeUndefined()
  })

  it('ends every window’s row with the time left, the exact time on hover, that one reset is not checked since, and that no time was given', () => {
    const account = usageAccount({
      windows: [
        { kind: 'five_hour', label: null, usedPercent: 21, resetsAt: RESET },
        { kind: 'weekly', label: null, usedPercent: 50, resetsAt: WEEK },
        { kind: 'weekly', label: 'Opus', usedPercent: 40, resetsAt: null },
      ],
    })
    const windows = (at: Date) => planOf(planUsage([account]), at).agents[0]?.accounts[0]?.windows
    expect(windows(NOW)?.map((window) => [window.resets, window.resetsTitle])).toEqual([
      ['in 4h 55m', `Resets ${clock(RESET, NOW)} · in 4h 55m`],
      ['in 3d 22h', `Resets ${clock(WEEK, NOW)} · in 3d 22h`],
      ['no reset time', 'The provider gave no reset time for this window.'],
    ])
    // The time left moves with the clock, though nothing is read again.
    const later = new Date('2026-10-15T12:35:00.000Z')
    expect(windows(later)?.[0]?.resets).toBe('in 2h 25m')
    // Reset since it was read: said so, with no figure that could read as an empty limit.
    const after = new Date('2026-10-15T15:01:00.000Z')
    expect(windows(after)?.[0]).toMatchObject({
      resets: `reset ${clock(RESET, after)}`,
      resetsTitle: `Reset at ${clock(RESET, after)} · not checked since`,
      note: 'not checked since',
      unread: true,
    })
    expect(windows(after)?.[1]).not.toHaveProperty('unread')
  })

  it('shows the windows the runtime sends apart as reset, beside those still read, as not checked since', () => {
    // The runtime's clock has passed the five hours: it sends them in `resetWindows`, the week in `windows`.
    const [fiveHours, week] = claudeBoth.windows
    const sent = planUsage([
      { ...claudeBoth, windows: week === undefined ? [] : [week], resetWindows: fiveHours === undefined ? [] : [fiveHours] },
    ])
    const rows = (at: Date) => planOf(sent, at).agents[0]?.accounts[0]?.windows.map((window) => [window.label, window.unread === true])
    expect(rows(NOW)).toEqual([
      ['Week', false],
      ['5 hours', true],
    ])
    // The figure is still the week's alone.
    expect(planOf(sent, NOW).agents[0]).toMatchObject({ left: 60, limit: 'weekly limit' })
  })

  it('shows every window as not checked since where the runtime sends all of them apart', () => {
    const after = new Date('2026-10-20T00:00:00.000Z')
    const sent = planUsage([{ ...claudeBoth, windows: [], resetWindows: claudeBoth.windows, resetSince: true }])
    const [agent] = planOf(sent, after).agents
    expect(agent).toMatchObject({ unread: 'Reset since last check' })
    expect(agent?.accounts[0]?.windows.map((window) => [window.label, window.unread, window.resets])).toEqual(
      claudeBoth.windows.map((window) => [windowName(window), true, `reset ${clock(window.resetsAt ?? '', after)}`]),
    )
  })

  it('leaves out a window whose reset has passed, as unknown, and a model’s room with it', () => {
    const rooms: ReadonlyArray<ModelRoom> = [
      {
        agentId: 'claude-code',
        model: 'sonnet',
        accountId: 'acc_claude',
        accountName: 'personal',
        several: false,
        leftPercent: 3,
        resetsAt: RESET,
        kind: 'five_hour',
        label: null,
      },
    ]
    const usage = planUsage([claudeBoth])
    const after = new Date('2026-10-15T15:01:00.000Z')
    expect(planOf(usage, NOW).agents.map((agent) => [agent.left, agent.limit])).toEqual([[3, 'five-hour limit']])
    expect(roomOf({ id: 'claude-code:sonnet' }, rooms, usage, NOW)).toMatchObject({ left: 3 })
    // Its five hours have started again, and how much of them is used no one has said yet: the week says, alone.
    const [agent] = planOf(usage, after).agents
    expect([agent?.left, agent?.limit, agent?.accounts[0]?.windows.map((window) => window.label)]).toEqual([
      60,
      'weekly limit',
      ['5 hours', 'Week'],
    ])
    expect(roomOf({ id: 'claude-code:sonnet' }, rooms, usage, after)).toBeUndefined()
    expect(roomOf({ id: 'claude-code:' }, rooms, usage, after)).toEqual({ left: 60, until: clock(WEEK, after), account: null })
    // With none of its windows still known, it has no figure, and a model's room is no reading, never all of its plan.
    const fiveHours = planUsage([{ ...claudeBoth, windows: claudeBoth.windows.slice(0, 1) }])
    expect(planOf(fiveHours, after).agents).toMatchObject([
      { id: 'claude-code', unread: 'Reset since last check', accounts: [{ windows: [{ unread: true }] }] },
    ])
    expect(roomOf({ id: 'claude-code:sonnet' }, rooms, fiveHours, after)).toBeNull()
    expect(roomOf({ id: 'claude-code:' }, rooms, fiveHours, after)).toBeNull()
  })

  it('keeps an agent whose windows have all reset in the peek, with why it wasn’t read again, after every one with a figure', () => {
    const after = new Date('2026-10-20T00:00:00.000Z')
    const codex = usageAccount({ windows: [{ kind: 'weekly', label: null, usedPercent: 30, resetsAt: '2026-10-25T00:00:00.000Z' }] })
    for (const [fault, message] of [
      [
        { kind: 'expired', message: 'Sign-in expired. Claude Code renews it on its next run.' },
        'Sign-in expired. Claude Code renews it on its next run.',
      ],
      // Even one that passes on its own: with no numbers to keep to, it's all there is to say.
      [{ kind: 'unreachable', message: 'No reply. Tries again soon.' }, 'No reply. Tries again soon.'],
    ] as const) {
      const { agents } = planOf(planUsage([{ ...claudeBoth, fault }, codex]), after)
      expect(agents.map((agent) => [agent.name, agent.unread, agent.accounts.map((account) => account.fault)])).toEqual([
        [codex.agentName, undefined, [null]],
        ['Claude Code', 'Reset since last check', [message]],
      ])
    }
    // As the runtime sends it once every window has reset by its own clock: none of them, and that they reset.
    const sent = planUsage([
      {
        ...claudeBoth,
        windows: [],
        resetSince: true,
        fault: { kind: 'expired', message: 'Sign-in expired. Claude Code renews it on its next run.' },
      },
    ])
    expect(
      planOf(sent, after).agents.map((agent) => [agent.unread, agent.accounts.map((account) => [account.age, account.fault])]),
    ).toEqual([
      ['Reset since last check', [[expect.stringMatching(/^Last read /), 'Sign-in expired. Claude Code renews it on its next run.']]],
    ])
    // Signed out as well, it can't run: said as it is, not as unread.
    const [out] = planOf(planUsage([{ ...claudeBoth, fault: { kind: 'sign_in_again', message: 'Sign in.' } }]), after).agents
    expect([out?.stopped, out?.unread]).toEqual(['Signed out', undefined])
    // One never read with windows has nothing to say there yet, as before.
    expect(planOf(planUsage([{ ...claudeBoth, windows: [] }]), after).agents).toEqual([])
  })
})

/* The app's places under the tabs, as the finder's tests have them. */
const rootRoute = createRootRoute({
  component: () => (
    <TabsFrame>
      <Outlet />
    </TabsFrame>
  ),
})
const homeRoute = createRoute({ getParentRoute: () => rootRoute, path: '/', component: () => <p>Home screen</p> })
const projectRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/projects/$projectId',
  component: () => <textarea aria-label="Message the lead" />,
})

/** Settings, as its route has it: an agent's tab with the sign-in asked for started, the account's where one is named. */
function SettingsAt() {
  const { signIn, account } = useSearch({ strict: false }) as { signIn?: string; account?: string }
  const start = useStart({ recheck: true })
  return (
    <SettingsPage
      start={start}
      section="agents"
      onSection={() => {}}
      {...(signIn === undefined ? {} : { signIn })}
      {...(account === undefined ? {} : { account })}
    />
  )
}
const settingsRoute = createRoute({ getParentRoute: () => rootRoute, path: '/settings/$section', component: SettingsAt })

const windowAt = (path: string, usage: PlanUsage, host: Host = fakeHost(), overrides: Partial<Client> = {}) => {
  const router = createRouter({
    routeTree: rootRoute.addChildren([homeRoute, projectRoute, settingsRoute]),
    history: createMemoryHistory({ initialEntries: [path] }),
  })
  const fake = fakeClient({
    listProjects: vi.fn(async () => ({ cursor: 3, projects: [project] })),
    getPlanUsage: vi.fn(async () => usage),
    ...overrides,
  })
  withServices(<RouterProvider router={router} />, fake.client, host)
  return fake
}

const peek = () => screen.queryByRole('dialog', { name: 'Plan usage' })
const gauge = () => screen.findByRole('button', { name: /^Plan usage: / })

describe('the plan gauge in the bar', () => {
  it('shows the agent with least room in its label, from the feed too', async () => {
    const { emit } = windowAt('/', planUsage([codexWork]))
    expect((await gauge()).getAttribute('aria-label')).toBe(`Plan usage: Codex has 40% left, until ${clock(RESET)}`)
    expect(screen.queryByText(/Codex 40%/)).toBeNull()
    act(() => emit({ _tag: 'PlanUsage', usage: planUsage([codexWork, claude]) }))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: /^Plan usage: / }).getAttribute('aria-label')).toBe(
        `Plan usage: Claude Code has 3% left, until ${clock(RESET)}`,
      ),
    )
  })

  it('leaves out a window as its reset passes while it shows, though nothing is read again', async () => {
    vi.useRealTimers()
    vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'], now: new Date('2026-10-15T14:59:30.000Z') })
    windowAt('/', planUsage([claudeBoth]))
    expect((await gauge()).getAttribute('aria-label')).toBe(`Plan usage: Claude Code has 3% left, until ${clock(RESET)}`)
    act(() => {
      vi.advanceTimersByTime(60_000)
    })
    expect(screen.getByRole('button', { name: /^Plan usage: / }).getAttribute('aria-label')).toBe(
      `Plan usage: Claude Code has 60% left, until ${clock(WEEK)}`,
    )
  })

  it('isn’t there while nothing is read, nor for agents that share nothing', async () => {
    windowAt('/', planUsage([copilot, claudeKey]))
    await screen.findByRole('navigation', { name: 'Projects' })
    fireEvent.keyDown(window, { key: 'u', metaKey: true })
    expect(screen.queryByRole('button', { name: /^Plan usage/ })).toBeNull()
    expect(peek()).toBeNull()
  })

  it('opens on ⌘U on a Mac, from a field being typed in too', async () => {
    windowAt('/projects/p1', planUsage(), fakeHost({ platform: 'darwin' }))
    await gauge()
    const message = await screen.findByRole('textbox', { name: 'Message the lead' })
    message.focus()
    fireEvent.keyDown(message, { key: 'u', ctrlKey: true })
    expect(peek()).toBeNull()
    fireEvent.keyDown(message, { key: 'u', metaKey: true })
    await screen.findByRole('dialog', { name: 'Plan usage' })
  })

  it('reads every account again as it opens, a row per agent opening in place', async () => {
    const { client } = windowAt('/', planUsage([codexWork, codexSide, claude, copilot]))
    await userEvent.click(await gauge())
    const opened = await screen.findByRole('dialog', { name: 'Plan usage' })
    expect(client.getPlanUsage).toHaveBeenCalledWith({ refresh: true })
    expect(within(opened).queryByText('Claude Code is nearly out')).toBeNull()
    const [first, second] = within(opened).getAllByRole('button', { expanded: false })
    expect(first?.textContent).toContain('Claude Code')
    expect(second?.textContent).toContain(`side · Weekly limit · until ${clock('2026-10-19T09:00:00.000Z')}`)
    await userEvent.click(second!)
    expect(within(opened).getByText('work')).toBeTruthy()
    expect(within(opened).queryByText(/No reading for/)).toBeNull()
  })
})

describe('an account signed in again from its card in the bar’s peek', () => {
  it('opens Settings with that account’s sign-in started, not the agent’s first signed out', async () => {
    const side = usageAccount({
      accountId: 'acc_codex_side',
      accountName: 'side',
      windows: [{ kind: 'weekly', label: null, usedPercent: 20, resetsAt: WEEK }],
      fault: { kind: 'sign_in_again', message: 'Signed out. Sign in again to read usage.' },
    })
    // Codex as Settings reads it: two accounts signed out, the other one first, and Work signed in; its own login the one
    // way, so a sign-in starts at once.
    const codex: Status = {
      apiVersion: API_VERSION,
      appVersion: '0.0.0',
      agents: [
        {
          ...agents[1]!,
          ways: [],
          accounts: [
            { ...usual('acc_codex_other', 'signed_out'), name: 'other' },
            { ...usual('acc_codex_side', 'signed_out'), name: 'side' },
            { ...usual('acc_codex_work', 'signed_in'), name: 'work' },
          ],
        },
      ],
    }
    const { client } = windowAt('/', planUsage([codexWork, side]), fakeHost(), { status: vi.fn(async () => codex) })
    await userEvent.click(await gauge())
    const opened = await screen.findByRole('dialog', { name: 'Plan usage' })
    await userEvent.click(within(opened).getByRole('button', { name: /^Codex/ }))
    // A minute on: Settings reads the agents again as it opens, and starts the sign-in once that read is newer than it.
    vi.setSystemTime(new Date(NOW.getTime() + 60_000))
    await userEvent.click(within(within(opened).getByRole('group', { name: 'side' })).getByRole('button', { name: 'Sign in' }))
    await waitFor(() => expect(client.signInAccount).toHaveBeenCalledWith({ accountId: 'acc_codex_side' }))
    expect(client.signInAccount).toHaveBeenCalledTimes(1)
    expect(peek()).toBeNull()
  })
})

describe('the model picker', () => {
  it('shows models and effort without account names or usage and does not read account rooms', async () => {
    const fake = fakeClient({ getPlanUsage: vi.fn(async () => planUsage([codexWork, codexSide, claude])) })
    withServices(
      <ModelChoice
        owner="Lead"
        agents={agents.filter((agent) => agent.signIn !== 'signed_out')}
        projectId="p1"
        value={{ agentId: 'codex', model: 'gpt-5.2-codex', effort: null }}
        onChange={vi.fn()}
      />,
      fake.client,
    )
    await userEvent.click(await screen.findByRole('button', { name: /^Lead: / }))
    const model = await screen.findByRole('radio', { name: /gpt-5\.2-codex/ })
    expect(model.textContent).not.toMatch(/%|work|side|until/)
    expect(screen.queryByText(/% left/)).toBeNull()
    expect(fake.client.getModelRooms).not.toHaveBeenCalled()
    expect(fake.client.getPlanUsage).not.toHaveBeenCalled()
  })
})

describe('a step held before its agent ran out', () => {
  it('says it waits for the agent, which isn’t out yet', () => {
    expect(waitsWords('Codex', '14:00', 'review', 3)).toBe('The review waits for Codex until 14:00')
    expect(waitsWords('Codex', '14:00', undefined, 3)).toBe('Waiting for Codex until 14:00')
    expect(waitsWords('Codex', '14:00', 'review', 0)).toBe('The review waits: Codex is out of usage until 14:00')
    expect(waitsWords('Codex', '14:00')).toBe('Codex is out of usage until 14:00')
  })
})

describe('a sign-in that ends soon, in the bar (DEV-196)', () => {
  const ENDS = '2026-10-18T09:00:00.000Z'
  const ending = {
    agentId: 'claude-code',
    agentName: 'Claude Code',
    accountId: 'acc_claude',
    accountName: 'personal',
    several: false,
    endsAt: ENDS,
    stage: 'soon' as const,
  }

  it('says nothing while all is well', async () => {
    windowAt('/', planUsage([claude]))
    await gauge()
    expect(screen.queryByText(/sign-in ends/)).toBeNull()
  })

  it('says whose and by when, naming the account where the agent has several, and goes at once when put aside', async () => {
    const fake = windowAt('/', { ...planUsage([claude]), endings: [{ ...ending, several: true }] })
    const said = await screen.findByText(`Claude Code (personal)’s sign-in ends by ${clock(ENDS, NOW)}`)
    expect(said).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Dismiss' }))
    expect(fake.client.dismissSignInEnding).toHaveBeenCalledWith({ accountId: 'acc_claude', endsAt: ENDS, stage: 'soon' })
    expect(screen.queryByText(/sign-in ends/)).toBeNull()
  })

  it('says it has ended where the runtime says so, its date passed or its check signed out before it', async () => {
    // Its date is days off: the check already said signed out, and the bar says what the row does.
    windowAt('/', { ...planUsage([claude]), endings: [{ ...ending, stage: 'ended' as const }] })
    expect(await screen.findByText('Claude Code’s sign-in has ended')).toBeTruthy()
  })
})

describe('an agent turned off, as the window has plan usage', () => {
  it('goes from the bar at once, before the runtime answers, and stays gone over an older view', async () => {
    const older = {
      ...planUsage([codexWork, claude]),
      endings: [
        {
          agentId: 'claude-code',
          agentName: 'Claude Code',
          accountId: 'acc_claude',
          accountName: 'personal',
          several: false,
          endsAt: '2026-10-18T09:00:00.000Z',
          stage: 'soon' as const,
        },
      ],
    }
    // The runtime never answers the switch.
    const fake = windowAt('/', older, fakeHost(), { setAgentOff: vi.fn(() => new Promise<never>(() => {})) })
    await screen.findByText(/Claude Code’s sign-in ends/)
    const { result } = renderHook(() => useSetAgentOff(), {
      wrapper: ({ children }) => <ServicesProvider value={servicesFor(fake.client)}>{children}</ServicesProvider>,
    })
    act(() => result.current({ agentId: 'claude-code', off: true }))
    expect(screen.queryByText(/sign-in ends/)).toBeNull()
    expect((await gauge()).getAttribute('aria-label')).toContain('Codex')
    act(() => fake.emit({ _tag: 'PlanUsage', usage: older }))
    expect(screen.queryByText(/sign-in ends/)).toBeNull()
    expect((await gauge()).getAttribute('aria-label')).toContain('Codex')
  })
})
