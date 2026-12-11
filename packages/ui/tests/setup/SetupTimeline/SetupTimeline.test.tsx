import { render, screen, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { type FolderSetup, SetupTimeline } from '../../../src/setup/SetupTimeline/SetupTimeline'

/*
 * A repository's setup, opened: each line changed where it is, kept as the person leaves it or presses Enter, left as
 * it was with Escape, whatever the blur after it does; the commands moved and taken out; and whose it is.
 */

const SETUP: FolderSetup = { by: 'agent', copy: ['.env'], commands: ['bun install', 'bun run build'], teardown: [] }

const show = (setup: FolderSetup | null = SETUP, error?: string) => {
  const onChange = vi.fn()
  const onClear = vi.fn()
  const { unmount } = render(
    <SetupTimeline setup={setup} onChange={onChange} onClear={onClear} {...(error === undefined ? {} : { error })} />,
  )
  return { onChange, onClear, unmount }
}

const step = (name: string) => within(screen.getByRole('region', { name }))

describe('a repository’s setup', () => {
  it('keeps a line changed as the person leaves it, and only where it changed', async () => {
    const { onChange } = show()
    const commands = step('Then it runs, in order')
    await userEvent.click(commands.getByRole('button', { name: 'bun install' }))
    await userEvent.type(commands.getByRole('textbox', { name: 'The command' }), ' --frozen-lockfile  ')
    await userEvent.click(document.body)
    expect(onChange).toHaveBeenCalledOnce()
    expect(onChange).toHaveBeenCalledWith({ copy: ['.env'], commands: ['bun install --frozen-lockfile', 'bun run build'], teardown: [] })
    // Opened and left as it was, nothing is kept.
    await userEvent.click(commands.getByRole('button', { name: 'bun run build' }))
    await userEvent.keyboard('{Enter}')
    expect(onChange).toHaveBeenCalledOnce()
  })

  it('leaves a line as it was with Escape, and the blur as its field goes keeps nothing', async () => {
    const { onChange } = show()
    const files = step('Copied in from your checkout')
    await userEvent.click(files.getByRole('button', { name: '.env' }))
    await userEvent.type(files.getByRole('textbox', { name: 'The file' }), '.local{Escape}')
    await userEvent.click(document.body)
    expect(onChange).not.toHaveBeenCalled()
    expect(files.getByRole('button', { name: '.env' })).toBeTruthy()
  })

  it('takes a line emptied out', async () => {
    const { onChange } = show()
    const commands = step('Then it runs, in order')
    await userEvent.click(commands.getByRole('button', { name: 'bun run build' }))
    await userEvent.clear(commands.getByRole('textbox', { name: 'The command' }))
    await userEvent.keyboard('{Enter}')
    expect(onChange).toHaveBeenCalledWith({ copy: ['.env'], commands: ['bun install'], teardown: [] })
  })

  it('adds several to a step one after another, what is typed as it is left too, and nothing Escape leaves', async () => {
    const { onChange } = show(null)
    const teardown = step('As its folder goes')
    await userEvent.click(teardown.getByRole('button', { name: 'Add a command' }))
    const field = teardown.getByRole('textbox', { name: 'Add a command' })
    await userEvent.type(field, 'docker compose down{Enter}')
    expect(field).toBe(document.activeElement)
    await userEvent.type(field, 'rm -rf .cache')
    await userEvent.click(document.body)
    expect(onChange).toHaveBeenNthCalledWith(1, { copy: [], commands: [], teardown: ['docker compose down'] })
    expect(onChange).toHaveBeenNthCalledWith(2, { copy: [], commands: [], teardown: ['rm -rf .cache'] })
    await userEvent.click(teardown.getByRole('button', { name: 'Add a command' }))
    await userEvent.type(teardown.getByRole('textbox', { name: 'Add a command' }), 'make clean{Escape}')
    await userEvent.click(document.body)
    expect(onChange).toHaveBeenCalledTimes(2)
  })

  it('moves a command up and takes one out; a file has no order to move in', async () => {
    const { onChange } = show()
    const commands = step('Then it runs, in order')
    expect(commands.queryByRole('button', { name: 'Run bun install earlier' })).toBeNull()
    await userEvent.click(commands.getByRole('button', { name: 'Run bun run build earlier' }))
    expect(onChange).toHaveBeenLastCalledWith({ copy: ['.env'], commands: ['bun run build', 'bun install'], teardown: [] })
    await userEvent.click(commands.getByRole('button', { name: 'Run bun install no more' }))
    expect(onChange).toHaveBeenLastCalledWith({ copy: ['.env'], commands: ['bun run build'], teardown: [] })
    const files = step('Copied in from your checkout')
    expect(files.queryByRole('button', { name: /earlier$/ })).toBeNull()
    await userEvent.click(files.getByRole('button', { name: 'Copy .env no more' }))
    expect(onChange).toHaveBeenLastCalledWith({ copy: [], commands: ['bun install', 'bun run build'], teardown: [] })
  })

  it('says whose it is, why the last change didn’t hold, and hands it back for an agent to record again', async () => {
    const { onClear } = show(SETUP, 'Couldn’t keep the setup.')
    expect(screen.getByText('Recorded by an agent as it set a task up; yours once you change it')).toBeTruthy()
    expect(screen.getByRole('alert').textContent).toContain('Couldn’t keep the setup.')
    // Asked first: Keep it, or Escape, leaves it as it is.
    await userEvent.click(screen.getByRole('button', { name: 'Let an agent record it again' }))
    expect(screen.getByText('Clear this setup? The next task’s agent records it again.')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Keep it' }))
    await userEvent.click(screen.getByRole('button', { name: 'Let an agent record it again' }))
    await userEvent.keyboard('{Escape}')
    expect(screen.queryByRole('button', { name: 'Clear it' })).toBeNull()
    expect(onClear).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Let an agent record it again' }))
    await userEvent.click(screen.getByRole('button', { name: 'Clear it' }))
    expect(onClear).toHaveBeenCalledOnce()
  })

  it('says the person’s is theirs, and none recorded has nothing to hand back', () => {
    const { unmount } = show({ ...SETUP, by: 'person' })
    expect(screen.getByText('Yours: an agent asks before it changes it')).toBeTruthy()
    unmount()
    show(null)
    expect(screen.getByText('An agent records one as it first sets a task up')).toBeTruthy()
    expect(screen.getByText('Nothing run')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Let an agent record it again' })).toBeNull()
  })
})
