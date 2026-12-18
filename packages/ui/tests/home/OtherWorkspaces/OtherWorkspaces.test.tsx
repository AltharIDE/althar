import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { OtherWorkspaces } from '../../../src/home/OtherWorkspaces/OtherWorkspaces'
import { Home } from '../../../src/screens/Home/Home'

const HOMES = [
  { id: 'studio', name: 'studio', icon: 'home', yours: 2 },
  { id: 'cloud', name: 'Althar Cloud', icon: 'cloud', yours: 1 },
  { id: 'vps', name: 'vps', icon: 'home', yours: 0 },
] as const

describe('what waits in the person’s other workspaces', () => {
  it('names each workspace where something waits, with how many, and goes there when pressed', () => {
    const onOpen = vi.fn()
    render(<OtherWorkspaces workspaces={HOMES} onOpen={onOpen} />)
    const line = within(screen.getByRole('navigation', { name: 'In your other workspaces' }))
    expect(line.getAllByRole('button').map((one) => one.getAttribute('aria-label'))).toEqual([
      'studio, 2 things need you there',
      'Althar Cloud, 1 thing needs you there',
    ])
    fireEvent.click(line.getByRole('button', { name: 'Althar Cloud, 1 thing needs you there' }))
    expect(onOpen).toHaveBeenCalledWith('cloud')
  })

  it('draws nothing where nothing waits elsewhere', () => {
    const { container } = render(<OtherWorkspaces workspaces={HOMES.map((workspace) => ({ ...workspace, yours: 0 }))} onOpen={vi.fn()} />)
    expect(container).toBeEmptyDOMElement()
  })

  it('says it in the window’s own words where it gives them', () => {
    render(<OtherWorkspaces workspaces={HOMES} onOpen={vi.fn()} text={{ label: 'Elsewhere', workspace: (name) => `Go to ${name}` }} />)
    expect(within(screen.getByRole('navigation', { name: 'Elsewhere' })).getByRole('button', { name: 'Go to studio' })).toBeInTheDocument()
  })

  it('sits over the workspace, at rest or busy, where the window gives it', () => {
    const elsewhere = <OtherWorkspaces workspaces={HOMES} onOpen={vi.fn()} />
    const { rerender } = render(<Home waiting={0} running={[]} since={[]} looked="now" projects={[]} elsewhere={elsewhere} />)
    expect(screen.getByRole('navigation', { name: 'In your other workspaces' })).toBeInTheDocument()
    rerender(<Home waiting={0} running={[]} since={[]} looked="now" projects={[]} />)
    expect(screen.queryByRole('navigation', { name: 'In your other workspaces' })).toBeNull()
  })
})
