import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { type AcpConnectionDraft, AgentCatalog, type AgentCatalogProps } from '../../../src/setup/AgentCatalog/AgentCatalog'

const item = {
  id: 'goose',
  name: 'Goose',
  description: 'An engineering agent',
  version: '1.2.3',
  guide: 'https://example.test/setup',
  command: 'goose',
  args: ['acp'],
  mode: 'approve',
  readerMode: 'approve',
}
const props = (): AgentCatalogProps => ({
  items: [item],
  connections: [],
  onSave: vi.fn(),
  onCheck: vi.fn(),
  onRemove: vi.fn(),
  onRefresh: vi.fn(),
  onGuide: vi.fn(),
})

describe('the agent catalog', () => {
  it('browses metadata and filters it without saving or checking a connection', () => {
    const p = props()
    render(<AgentCatalog {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Browse agents' }))
    expect(p.onRefresh).toHaveBeenCalledOnce()
    const dialog = screen.getByRole('dialog', { name: 'Connect an agent' })
    expect(within(dialog).getByText('Goose')).toBeVisible()
    fireEvent.change(within(dialog).getByRole('searchbox', { name: 'Search agents' }), { target: { value: 'not-there' } })
    expect(within(dialog).getByText(/No agents match/)).toBeVisible()
    expect(p.onSave).not.toHaveBeenCalled()
    expect(p.onCheck).not.toHaveBeenCalled()
  })

  it('says the registry is empty rather than that a search found nothing, and holds the list’s place while it is first read', () => {
    const p = props()
    const view = render(<AgentCatalog {...p} items={[]} />)
    fireEvent.click(screen.getByRole('button', { name: 'Browse agents' }))
    const dialog = screen.getByRole('dialog', { name: 'Connect an agent' })
    expect(within(dialog).getByText('No agents in the registry yet')).toBeVisible()
    expect(within(dialog).queryByText(/No agents match/)).toBeNull()
    view.rerender(<AgentCatalog {...p} items={[]} refreshing />)
    expect(within(dialog).queryByText('No agents in the registry yet')).toBeNull()
    expect(within(dialog).getByRole('status')).toHaveTextContent('Refreshing the agent registry…')
    view.rerender(<AgentCatalog {...p} items={[]} problem="The registry could not be reached." />)
    expect(within(dialog).getByRole('alert')).toHaveTextContent('could not be reached')
    expect(within(dialog).queryByText('No agents in the registry yet')).toBeNull()
  })

  it('goes from the search down the agents that can be connected and back, and empties the search before it closes', () => {
    const p = props()
    render(<AgentCatalog {...p} items={[item, { ...item, id: 'kiro', name: 'Kiro', command: null }, { ...item, id: 'pi', name: 'Pi' }]} />)
    fireEvent.click(screen.getByRole('button', { name: 'Browse agents' }))
    const search = screen.getByRole('searchbox', { name: 'Search agents' })
    fireEvent.keyDown(search, { key: 'ArrowDown' })
    expect(screen.getByRole('button', { name: 'Connect Goose' })).toHaveFocus()
    fireEvent.keyDown(screen.getByRole('button', { name: 'Connect Goose' }), { key: 'ArrowDown' })
    expect(screen.getByRole('button', { name: 'Connect Pi' })).toHaveFocus()
    fireEvent.keyDown(screen.getByRole('button', { name: 'Connect Pi' }), { key: 'ArrowUp' })
    fireEvent.keyDown(screen.getByRole('button', { name: 'Connect Goose' }), { key: 'ArrowUp' })
    expect(search).toHaveFocus()
    fireEvent.change(search, { target: { value: 'pi' } })
    fireEvent.keyDown(search, { key: 'Escape' })
    expect(search).toHaveValue('')
    expect(screen.getByRole('dialog', { name: 'Connect an agent' })).toBeVisible()
  })

  it('preserves registry provenance and literal arguments when saving a connection', () => {
    const p = props()
    render(<AgentCatalog {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Browse agents' }))
    fireEvent.click(screen.getByRole('button', { name: 'Connect Goose' }))
    fireEvent.change(screen.getByLabelText('Arguments'), { target: { value: '["acp","a space","$(nothing)"]' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save connection' }))
    expect(p.onSave).toHaveBeenCalledWith(
      expect.objectContaining({ registryId: 'goose', registryVersion: '1.2.3', args: ['acp', 'a space', '$(nothing)'], mode: 'approve' }),
      expect.any(Function),
    )
    expect(p.onCheck).not.toHaveBeenCalled()
  })

  it('closes its form as what it holds is saved, and never one opened or written in since', () => {
    const saves: Array<() => void> = []
    const p = { ...props(), onSave: vi.fn((_: AcpConnectionDraft, saved?: () => void) => void saves.push(saved!)) }
    render(<AgentCatalog {...p} />)
    const write = (name: string) => {
      fireEvent.change(screen.getByLabelText('Name'), { target: { value: name } })
      fireEvent.change(screen.getByLabelText('Executable'), { target: { value: 'agent' } })
    }
    const save = () => fireEvent.click(screen.getByRole('button', { name: 'Save connection' }))
    fireEvent.click(screen.getByRole('button', { name: 'Add command' }))
    write('First')
    save()
    fireEvent.click(within(screen.getByRole('dialog')).getAllByRole('button', { name: 'Close' })[0]!)
    fireEvent.click(screen.getByRole('button', { name: 'Add command' }))
    write('Second')
    act(() => saves.shift()?.())
    expect(screen.getByLabelText('Name')).toHaveValue('Second')
    save()
    write('Second, renamed')
    act(() => saves.shift()?.())
    expect(screen.getByLabelText('Name')).toHaveValue('Second, renamed')
    save()
    act(() => saves.shift()?.())
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('puts a validation error at the argument field and retains the draft when another settings section shows', () => {
    const p = props()
    const view = render(<AgentCatalog {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Add command' }))
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'My agent' } })
    fireEvent.change(screen.getByLabelText('Executable'), { target: { value: '/path/to/agent' } })
    fireEvent.change(screen.getByLabelText('Arguments'), { target: { value: 'not json' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save connection' }))
    expect(screen.getByLabelText('Arguments')).toHaveFocus()
    expect(screen.getByRole('alert')).toHaveTextContent('Use a JSON array')
    expect(p.onSave).not.toHaveBeenCalled()
    view.rerender(<AgentCatalog {...p} active={false} />)
    expect(screen.queryByRole('dialog')).toBeNull()
    view.rerender(<AgentCatalog {...p} />)
    expect(screen.getByLabelText('Name')).toHaveValue('My agent')
    expect(screen.getByLabelText('Arguments')).toHaveValue('not json')
  })

  it('keeps an unavailable platform out of Connect, and shows an offline catalog problem with a retry', () => {
    const p = props()
    render(<AgentCatalog {...p} items={[{ ...item, command: null }]} problem="The registry could not be reached." />)
    fireEvent.click(screen.getByRole('button', { name: 'Browse agents' }))
    expect(screen.getByRole('button', { name: 'Connect Goose' })).toBeDisabled()
    expect(screen.getByRole('alert')).toHaveTextContent('could not be reached')
    expect(screen.getByRole('button', { name: 'Refresh registry' })).toBeEnabled()
  })
  it('explains a qualification blocker without describing it as a missing platform', () => {
    render(<AgentCatalog {...props()} items={[{ ...item, command: null, problem: 'This agent’s Script tool bypasses permissions.' }]} />)
    fireEvent.click(screen.getByRole('button', { name: 'Browse agents' }))
    expect(screen.getByText('This agent’s Script tool bypasses permissions.')).toBeVisible()
    expect(screen.queryByText('No distribution for this device')).toBeNull()
    expect(screen.getByRole('button', { name: 'Connect Goose' })).toBeDisabled()
  })

  it('opens a registry agent’s guide and keeps the custom command option available while the registry refreshes', () => {
    const p = props()
    render(<AgentCatalog {...p} refreshing items={[item, { ...item, id: 'other', name: 'Other', guide: null, version: null }]} />)
    fireEvent.click(screen.getByRole('button', { name: 'Browse agents' }))
    expect(screen.getByRole('status')).toHaveTextContent('Refreshing the agent registry…')
    expect(screen.getAllByRole('button', { name: 'Setup' })).toHaveLength(1)
    fireEvent.click(screen.getByRole('button', { name: 'Setup' }))
    expect(p.onGuide).toHaveBeenCalledExactlyOnceWith(item.guide)
    fireEvent.click(screen.getByRole('button', { name: 'Use a custom command' }))
    expect(screen.getByRole('dialog', { name: 'Add an agent command' })).toBeVisible()
    fireEvent.click(screen.getByRole('button', { name: 'Close' }))
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('checks a saved connection, offers cancellation while it checks, and edits it in place after a failure', () => {
    const p = props()
    const connection: AcpConnectionDraft = {
      id: 'acp-goose',
      name: 'Goose',
      command: 'goose',
      args: ['acp'],
      mode: 'approve',
      readerMode: 'read',
      modeOption: 'mode',
      modelOption: 'model',
      effortOption: 'effort',
      held: {},
      registryId: 'goose',
      registryVersion: '1.2.3',
    }
    const { rerender } = render(<AgentCatalog {...p} connections={[{ connection, state: 'unchecked', reason: null, version: null }]} />)
    fireEvent.click(screen.getByRole('button', { name: 'Check compatibility' }))
    expect(p.onCheck).toHaveBeenCalledExactlyOnceWith(connection.id)
    rerender(<AgentCatalog {...p} connections={[{ connection, state: 'checking', reason: null, version: null }]} />)
    expect(screen.getByRole('status')).toHaveTextContent('Checking compatibility…')
    expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Cancel and remove' }))
    expect(p.onRemove).toHaveBeenCalledExactlyOnceWith(connection.id)
    rerender(<AgentCatalog {...p} connections={[{ connection, state: 'failed', reason: 'Sign in first.', version: '1.2.3' }]} />)
    expect(screen.getByText(/Compatibility check failed · 1.2.3/)).toBeVisible()
    expect(screen.getByRole('alert')).toHaveTextContent('Sign in first.')
    fireEvent.click(screen.getByRole('button', { name: 'Edit' }))
    const command = screen.getByLabelText('Executable')
    expect(command).toHaveValue('goose')
    fireEvent.change(command, { target: { value: ' /opt/goose ' } })
    fireEvent.change(screen.getByLabelText('Mode for reading'), { target: { value: '' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save connection' }))
    expect(p.onSave).toHaveBeenCalledExactlyOnceWith(
      { ...connection, command: '/opt/goose', readerMode: null, env: {} },
      expect.any(Function),
    )
    act(() => vi.mocked(p.onSave).mock.calls[0]?.[1]?.())
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('opens the advanced section at invalid option and environment fields and saves only valid literal values', () => {
    const p = props()
    render(<AgentCatalog {...p} />)
    fireEvent.click(screen.getByRole('button', { name: 'Add command' }))
    const save = screen.getByRole('button', { name: 'Save connection' })
    const name = screen.getByLabelText('Name')
    const command = screen.getByLabelText('Executable')
    const args = screen.getByLabelText('Arguments')
    const held = screen.getByLabelText('Options to keep fixed')
    const environment = screen.getByLabelText('Environment variables')
    fireEvent.click(save)
    expect(name).toHaveFocus()
    fireEvent.change(name, { target: { value: ' My agent ' } })
    fireEvent.click(save)
    expect(command).toHaveFocus()
    fireEvent.change(command, { target: { value: 'agent' } })
    fireEvent.change(args, { target: { value: '["acp", 1]' } })
    fireEvent.click(save)
    expect(args).toHaveFocus()
    expect(args).toHaveAccessibleDescription('Each argument must be a string in a JSON array.')
    fireEvent.change(args, { target: { value: '["acp"]' } })
    fireEvent.change(held, { target: { value: '{' } })
    fireEvent.click(save)
    expect(held).toHaveFocus()
    expect(held.closest('details')).toHaveAttribute('open')
    fireEvent.change(held, { target: { value: '{"model": 1}' } })
    fireEvent.click(save)
    expect(held).toHaveAccessibleDescription('Each held option needs a string value.')
    fireEvent.change(held, { target: { value: '{"model": "large"}' } })
    fireEvent.change(environment, { target: { value: '{' } })
    fireEvent.click(save)
    expect(environment).toHaveFocus()
    expect(environment).toHaveAccessibleDescription('Use a JSON object of environment variables and values.')
    fireEvent.change(environment, { target: { value: '{"bad-name": "yes"}' } })
    fireEvent.click(save)
    expect(environment).toHaveAccessibleDescription('Each environment variable needs a valid name and a string value.')
    expect(p.onSave).not.toHaveBeenCalled()
    fireEvent.change(environment, { target: { value: '{"AGENT_DEBUG": "0"}' } })
    fireEvent.click(save)
    expect(p.onSave).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ name: 'My agent', held: { model: 'large' }, env: { AGENT_DEBUG: '0' }, args: ['acp'] }),
      expect.any(Function),
    )
  })
})
