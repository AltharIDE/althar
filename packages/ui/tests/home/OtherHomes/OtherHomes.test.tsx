import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { OtherHomes } from '../../../src/home/OtherHomes/OtherHomes'
import { Home } from '../../../src/screens/Home/Home'

const HOMES = [
  { id: 'studio', name: 'studio', icon: 'home', yours: 2 },
  { id: 'cloud', name: 'Althar Cloud', icon: 'cloud', yours: 1 },
  { id: 'vps', name: 'vps', icon: 'home', yours: 0 },
] as const

describe('what waits in the person’s other homes', () => {
  it('names each home where something waits, with how many, and goes there when pressed', () => {
    const onOpen = vi.fn()
    render(<OtherHomes homes={HOMES} onOpen={onOpen} />)
    const line = within(screen.getByRole('navigation', { name: 'In your other homes' }))
    expect(line.getAllByRole('button').map((one) => one.getAttribute('aria-label'))).toEqual([
      'studio, 2 things need you there',
      'Althar Cloud, 1 thing needs you there',
    ])
    fireEvent.click(line.getByRole('button', { name: 'Althar Cloud, 1 thing needs you there' }))
    expect(onOpen).toHaveBeenCalledWith('cloud')
  })

  it('draws nothing where nothing waits elsewhere', () => {
    const { container } = render(<OtherHomes homes={HOMES.map((home) => ({ ...home, yours: 0 }))} onOpen={vi.fn()} />)
    expect(container).toBeEmptyDOMElement()
  })

  it('says it in the window’s own words where it gives them', () => {
    render(<OtherHomes homes={HOMES} onOpen={vi.fn()} text={{ label: 'Elsewhere', home: (name) => `Go to ${name}` }} />)
    expect(within(screen.getByRole('navigation', { name: 'Elsewhere' })).getByRole('button', { name: 'Go to studio' })).toBeInTheDocument()
  })

  it('sits over the home, at rest or busy, where the window gives it', () => {
    const elsewhere = <OtherHomes homes={HOMES} onOpen={vi.fn()} />
    const { rerender } = render(<Home waiting={0} running={[]} since={[]} looked="now" projects={[]} elsewhere={elsewhere} />)
    expect(screen.getByRole('navigation', { name: 'In your other homes' })).toBeInTheDocument()
    rerender(<Home waiting={0} running={[]} since={[]} looked="now" projects={[]} />)
    expect(screen.queryByRole('navigation', { name: 'In your other homes' })).toBeNull()
  })
})
