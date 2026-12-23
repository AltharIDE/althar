import { render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { KESTREL, PROJECT_LIST, SINCE } from '../../../src/fixtures/home/home'
import { type HomeNeed, Home } from '../../../src/screens/Home/Home'

/* Home's words, as they count what happened, and the calls arriving at a home at rest. */

const need = (key: string, project: typeof KESTREL): HomeNeed => ({ key, project, line: <p>A call from {project.name}</p> })

afterEach(() => vi.restoreAllMocks())

describe('Home’s words', () => {
  it('says one thing happened since you looked', () => {
    render(<Home needs={[need('a', KESTREL)]} running={[]} since={SINCE.slice(0, 1)} looked="3 h ago" projects={PROJECT_LIST} />)
    expect(screen.getByRole('button', { name: '1 thing since you looked, 3 h ago' })).toBeInTheDocument()
  })

  it('heads the calls in the window’s words where it gives them', () => {
    render(
      <Home needs={[need('a', KESTREL)]} running={[]} since={[]} looked="3 h ago" projects={PROJECT_LIST} text={{ needs: 'For you' }} />,
    )
    expect(screen.getByRole('heading', { name: 'For you', level: 2 })).toBeInTheDocument()
  })
})

describe('the calls arriving at a home at rest', () => {
  /* Headings are among what arrives, and nothing else here animates them. */
  const arrivals = () => {
    const animate = vi.fn()
    Object.defineProperty(HTMLHeadingElement.prototype, 'animate', { value: animate, configurable: true, writable: true })
    return animate
  }
  afterEach(() => void delete (HTMLHeadingElement.prototype as unknown as Record<string, unknown>).animate)

  const fromRest = () => {
    const { rerender } = render(<Home running={[]} since={[]} looked="3 h ago" projects={PROJECT_LIST} />)
    rerender(<Home needs={[need('a', KESTREL)]} running={[]} since={[]} looked="3 h ago" projects={PROJECT_LIST} />)
  }

  it('arrive one after another', () => {
    const animate = arrivals()
    fromRest()
    expect(animate).toHaveBeenCalled()
  })

  it('come at once, without arriving, for reduced motion', () => {
    vi.spyOn(window, 'matchMedia').mockReturnValue({
      matches: true,
      addEventListener() {},
      removeEventListener() {},
    } as unknown as MediaQueryList)
    const animate = arrivals()
    fromRest()
    expect(screen.getByRole('heading', { name: 'Needs you' })).toBeInTheDocument()
    expect(screen.getByText('A call from Kestrel')).toBeInTheDocument()
    expect(animate).not.toHaveBeenCalled()
  })

  it('don’t arrive again when the home is drawn with them', () => {
    const animate = arrivals()
    render(<Home needs={[need('a', KESTREL)]} running={[]} since={[]} looked="3 h ago" projects={PROJECT_LIST} />)
    expect(screen.getByRole('heading', { name: 'Needs you' })).toBeInTheDocument()
    expect(animate).not.toHaveBeenCalled()
  })
})
