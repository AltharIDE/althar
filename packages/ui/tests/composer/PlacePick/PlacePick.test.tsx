import { render, screen, within } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { PROJECT_LIST } from '../../../src/fixtures/home/home'
import { Pickers, PlacePick } from '../../../src/composer/PlacePick/PlacePick'

/* Where what is asked goes: no project, a chat on this computer, or a project; and the pickers side by side. */

const PROJECTS = PROJECT_LIST.map(({ id, project }) => ({ id, project }))

describe('where what is asked goes', () => {
  it('names the place in its button, after what it is', () => {
    const { rerender } = render(<PlacePick value={null} projects={PROJECTS} computer="This Mac" onChange={vi.fn()} />)
    expect(screen.getByRole('button', { name: 'Where it goes: No project' })).toHaveTextContent('No project')
    rerender(<PlacePick value="halyard" projects={PROJECTS} computer="This Mac" onChange={vi.fn()} />)
    expect(screen.getByRole('button', { name: 'Where it goes: Halyard' })).toHaveTextContent('Halyard')
  })

  it('picks no project as null, and a project by its id, saying what each means', async () => {
    const onChange = vi.fn()
    render(<PlacePick value="kestrel" projects={PROJECTS} computer="This Mac" onChange={onChange} />)
    await userEvent.click(screen.getByRole('button', { name: 'Where it goes: Kestrel' }))
    const menu = within(await screen.findByRole('menu', { name: 'Where it goes' }))
    // No project first, then the projects in their order, each named alone.
    expect(menu.getAllByRole('menuitemradio')).toEqual(
      ['No project', 'Kestrel', 'Halyard', 'Tessera', 'Ferrous'].map((name) => menu.getByRole('menuitemradio', { name })),
    )
    expect(menu.getByRole('menuitemradio', { name: 'No project' })).toHaveAccessibleDescription('A chat on This Mac')
    expect(menu.getByRole('menuitemradio', { name: 'Kestrel' })).toHaveAccessibleDescription('To its coordinator')
    expect(menu.getByRole('menuitemradio', { name: 'Kestrel' })).toHaveAttribute('aria-checked', 'true')
    await userEvent.click(menu.getByRole('menuitemradio', { name: 'No project' }))
    expect(onChange).toHaveBeenLastCalledWith(null)
  })

  it('offers no chat on no project on a workspace that isn’t this computer', async () => {
    const onChange = vi.fn()
    render(<PlacePick value="kestrel" projects={PROJECTS} onChange={onChange} />)
    await userEvent.click(screen.getByRole('button', { name: 'Where it goes: Kestrel' }))
    const menu = within(await screen.findByRole('menu', { name: 'Where it goes' }))
    expect(menu.queryByRole('menuitemradio', { name: 'No project' })).toBeNull()
    await userEvent.click(menu.getByRole('menuitemradio', { name: 'Tessera' }))
    expect(onChange).toHaveBeenLastCalledWith('tessera')
  })

  it('asks where, with no place it can name', () => {
    render(<PlacePick value={null} projects={PROJECTS} onChange={vi.fn()} />)
    expect(screen.getByRole('button', { name: 'Where it goes' })).toHaveTextContent('Where it goes')
  })

  it('says it in the window’s words', () => {
    render(
      <PlacePick
        value={null}
        projects={PROJECTS}
        computer="this PC"
        onChange={vi.fn()}
        text={{ label: 'Goes to', none: 'Just a chat', noneNote: (on) => `Kept on ${on}` }}
      />,
    )
    expect(screen.getByRole('button', { name: 'Goes to: Just a chat' })).toBeInTheDocument()
  })
})

describe('the pickers side by side', () => {
  it('puts a hairline between each, none before the first, and leaves out what isn’t a picker', () => {
    const { container } = render(
      <Pickers>
        <button type="button">Where</button>
        {null}
        <button type="button">Who</button>
        {false}
        <button type="button">How hard</button>
      </Pickers>,
    )
    const row = container.firstElementChild as HTMLElement
    expect([...row.children].map((child) => child.textContent || 'rule')).toEqual(['Where', 'rule', 'Who', 'rule', 'How hard'])
    expect(row.querySelectorAll('[aria-hidden="true"]')).toHaveLength(2)
  })
})
