import { render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { RepositorySetups, type SetupRepository, shellColours } from '../../../src/setup/RepositorySetups/RepositorySetups'

/*
 * How a project's repositories get ready for a task: a line of shell coloured by what each word is, the tabs walked
 * from the keyboard, and the files copied kept as the person leaves them, as the commands are.
 */

/** Each coloured word of a line with what it is; the plain ones are left out. */
const coloured = (line: string) => {
  const { container, unmount } = render(<pre>{shellColours(line)}</pre>)
  const words = Array.from(container.querySelectorAll('span'), (one) => [one.className, one.textContent])
  unmount()
  return words
}

const repository = (id: string, more: Partial<SetupRepository> = {}): SetupRepository => ({
  id,
  name: id,
  checkout: `~/code/${id}`,
  setup: { by: 'agent', copy: ['.env'], commands: ['bun install'] },
  ...more,
})

describe('a line of shell', () => {
  it('colours each command after what joins them, and not a variable set before one', () => {
    expect(coloured('CI=1 bun install --frozen && echo "$HOME" | tee ${LOG}; ls')).toEqual([
      ['fn', 'bun'],
      ['flag', '--frozen'],
      ['punct', '&&'],
      ['fn', 'echo'],
      ['string', '"$HOME"'],
      ['punct', '|'],
      ['fn', 'tee'],
      ['var', '${LOG}'],
      ['punct', ';'],
      ['fn', 'ls'],
    ])
  })

  it('reads a comment to the line’s end, and a string left open as a string', () => {
    expect(coloured("cp '.env # kept")).toEqual([
      ['fn', 'cp'],
      ['string', "'.env # kept"],
    ])
    expect(coloured('make build # the slow part && more')).toEqual([
      ['fn', 'make'],
      ['comment', '# the slow part && more'],
    ])
  })
})

describe('the repositories’ setups', () => {
  it('walks its tabs from the keyboard, round from either end', async () => {
    render(
      <RepositorySetups repositories={[repository('api'), repository('web'), repository('infra')]} onChange={vi.fn()} onClear={vi.fn()} />,
    )
    const selected = () => screen.getByRole('tab', { selected: true }).textContent
    await userEvent.click(screen.getByRole('tab', { name: 'api' }))

    await userEvent.keyboard('{ArrowLeft}')
    expect(selected()).toBe('infra')
    expect(document.activeElement).toBe(screen.getByRole('tab', { name: 'infra' }))
    await userEvent.keyboard('{ArrowRight}')
    expect(selected()).toBe('api')
    await userEvent.keyboard('{End}')
    expect(selected()).toBe('infra')
    await userEvent.keyboard('{Home}')
    expect(selected()).toBe('api')
    // Any other key is the person's.
    await userEvent.keyboard('{ArrowDown}')
    expect(selected()).toBe('api')
  })

  it('keeps the files copied as the person leaves them, with the commands as they stand', async () => {
    const onChange = vi.fn()
    render(<RepositorySetups repositories={[repository('api')]} onChange={onChange} onClear={vi.fn()} />)
    const files = screen.getByRole('textbox', { name: 'api: files copied from your checkout' })
    await userEvent.click(files)
    await userEvent.type(files, '{Enter}  config/local.yml  {Enter}{Enter}')
    await userEvent.tab()
    expect(onChange).toHaveBeenCalledWith('api', { copy: ['.env', 'config/local.yml'], commands: ['bun install'], teardown: [] })
  })

  it('keeps the teardown as the person leaves it, with the rest as it stands', async () => {
    const onChange = vi.fn()
    render(
      <RepositorySetups
        repositories={[repository('api', { setup: { by: 'agent', copy: ['.env'], commands: ['docker compose up -d'], teardown: [] } })]}
        onChange={onChange}
        onClear={vi.fn()}
      />,
    )
    const teardown = screen.getByRole('textbox', { name: 'api: teardown' })
    expect(teardown.getAttribute('placeholder')).toBe('Nothing to undo.')
    await userEvent.click(teardown)
    await userEvent.type(teardown, '  docker compose down --volumes  {Enter}{Enter}')
    await userEvent.tab()
    expect(onChange).toHaveBeenCalledWith('api', {
      copy: ['.env'],
      commands: ['docker compose up -d'],
      teardown: ['docker compose down --volumes'],
    })
  })

  it('says only that new tasks use a setup no one is named as having, and why the last change didn’t hold', () => {
    render(
      <RepositorySetups
        repositories={[repository('api', { setup: { copy: [], commands: ['bun install'] } })]}
        onChange={vi.fn()}
        onClear={vi.fn()}
        error="Couldn’t save the setup."
      />,
    )
    expect(screen.getByText('New tasks use this; existing worktrees keep their setup.')).toBeTruthy()
    expect(screen.getByText('Couldn’t save the setup.')).toBeTruthy()
  })

  it('shows nothing for a project with no repositories', () => {
    const { container } = render(<RepositorySetups repositories={[]} onChange={vi.fn()} onClear={vi.fn()} />)
    expect(container.innerHTML).toBe('')
  })
})
