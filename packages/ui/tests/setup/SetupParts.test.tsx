import { act, fireEvent, render, screen } from '@testing-library/react'
import { createRef } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { Icon } from '../../src/foundations/Icon/Icon'
import { CommandMatch } from '../../src/foundations/vocabulary'
import { CommandToken, NewCommandHint } from '../../src/setup/Charter/Charter'
import { Connections } from '../../src/setup/Connections/Connections'
import { ControlAgents, ControlLink } from '../../src/setup/ControlCenter/ControlCenter'
import { NamingRule } from '../../src/setup/Conventions/Conventions'
import { ProjectPulse } from '../../src/setup/ProjectPulse/ProjectPulse'
import { levelOf, pulseGrid } from '../../src/setup/ProjectPulse/pulse'
import { ProjectInk } from '../../src/foundations/ProjectMark/drawing'
import { SettingsLayout } from '../../src/setup/SettingsLayout/SettingsLayout'

/* Small parts of the settings, each at a case its stories don't reach. */

afterEach(() => {
  for (const name of ['scrollWidth', 'clientWidth']) delete (HTMLElement.prototype as unknown as Record<string, unknown>)[name]
})

describe('a command in a rule', () => {
  it('can be read whole on focus where its box cuts it short', async () => {
    Object.defineProperty(HTMLElement.prototype, 'scrollWidth', { configurable: true, get: () => 300 })
    Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get: () => 120 })
    render(<CommandToken pattern="pnpm replay --env staging --from 2026-09-25 refunds" />)
    fireEvent.focus(screen.getByText('pnpm replay --env staging --from 2026-09-25 refunds'))
    expect(await screen.findByRole('tooltip')).toHaveTextContent('pnpm replay --env staging --from 2026-09-25 refunds')
  })

  it('says why one wasn’t added under the id its field points at', () => {
    render(
      <NewCommandHint pattern="rm" match={CommandMatch.Prefix} onMatchChange={() => {}} error="Never already has it." errorId="why-not" />,
    )
    expect(document.getElementById('why-not')).toHaveTextContent('Never already has it.')
  })
})

describe('a naming pattern', () => {
  const rule = (value: string | null, onChange = vi.fn()) => {
    render(<NamingRule value={value} onChange={onChange} exampleOf={(p) => p} fallback="althar/{key}" repositories={[]} />)
    return { onChange, field: screen.getByRole('textbox', { name: 'Pattern' }) }
  }

  it('goes back to following the repository when its pattern is emptied', () => {
    const { onChange, field } = rule('mer/{key}')
    fireEvent.change(field, { target: { value: '  ' } })
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onChange).toHaveBeenCalledWith(null)
  })

  it('empties what was typed on Escape where there was none of its own', () => {
    const { onChange, field } = rule(null)
    fireEvent.change(field, { target: { value: 'mer/' } })
    fireEvent.keyDown(field, { key: 'Escape' })
    expect(field).toHaveValue('')
    expect(onChange).not.toHaveBeenCalled()
  })

  it('keeps what is being written where a pattern is set elsewhere, and gives it as the field is left', () => {
    const onChange = vi.fn()
    const shown = (value: string) => (
      <NamingRule value={value} onChange={onChange} exampleOf={(p) => p} fallback="althar/{key}" repositories={[]} />
    )
    const { rerender } = render(shown('mer/{key}'))
    const field = screen.getByRole('textbox', { name: 'Pattern' })
    fireEvent.change(field, { target: { value: 'mer/{key}-x' } })
    rerender(shown('main/{key}'))
    expect(field).toHaveValue('mer/{key}-x')
    fireEvent.blur(field)
    expect(onChange).toHaveBeenCalledWith('mer/{key}-x')
  })
})

describe('a project’s name', () => {
  it('renames nothing when the name typed is the one it has', () => {
    const onRename = vi.fn()
    render(<ProjectPulse name="Kestrel" seed="proj_1" ink={ProjectInk.Teal} days={null} onRename={onRename} onInk={() => {}} />)
    const field = screen.getByRole('textbox', { name: 'Name' })
    fireEvent.change(field, { target: { value: ' Kestrel ' } })
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onRename).not.toHaveBeenCalled()
    expect(field).toHaveValue('Kestrel')
  })
})

describe('a project’s pulse', () => {
  it('goes darker by what merged: none, one, two or three, four or five, more', () => {
    expect([0, 1, 2, 3, 4, 5, 6, 40].map(levelOf)).toEqual([0, 1, 2, 2, 3, 3, 4, 4])
  })

  it('has a square for each day across a change of the clocks, Monday first, ending today', () => {
    // Sunday 29 March 2026: the clocks went forward in Europe in the grid's first weeks.
    const grid = pulseGrid([{ day: '2026-03-29', merged: 2 }], new Date(2026, 5, 24, 18))
    const days = grid.cells.map((cell) => `${cell.at.getFullYear()}-${cell.at.getMonth() + 1}-${cell.at.getDate()}`)
    expect(new Set(days).size).toBe(days.length)
    expect(grid.cells[0]?.at.getDay()).toBe(1)
    expect(days.at(-1)).toBe('2026-6-24')
    expect(grid.total).toBe(2)
    expect(grid.busiest?.at.getDate()).toBe(29)
  })

  it('lands a roll whose end is never heard, as a hidden strip’s is, and turns to a dot pressed beside the wheel', () => {
    vi.useFakeTimers()
    try {
      const onInk = vi.fn()
      render(<ProjectPulse name="Kestrel" seed="proj_1" ink={ProjectInk.Teal} days={[]} onRename={() => {}} onInk={onInk} />)
      const strip = screen.getByRole('radiogroup', { name: 'Colour' })
      fireEvent.click(screen.getByRole('button', { name: 'Surprise me' }))
      expect(strip).toHaveAttribute('data-rolling')
      act(() => {
        vi.advanceTimersByTime(2000)
      })
      expect(strip).not.toHaveAttribute('data-rolling')
      // The wheel's copies either side are the pointer's alone.
      const [beside] = strip.querySelectorAll<HTMLButtonElement>('button[aria-hidden="true"]')
      fireEvent.click(beside ?? strip)
      expect(onInk).toHaveBeenLastCalledWith(ProjectInk.Rose)
    } finally {
      vi.useRealTimers()
    }
  })
})

describe('the services to connect', () => {
  it('draws a plug for a service with no mark of its own', () => {
    const plug = render(<Icon name="plug" size={16} />).container.innerHTML
    render(
      <Connections
        label="Code hosts and trackers"
        services={[{ id: 'forgejo', name: 'Forgejo' }]}
        connections={[]}
        onConnect={() => {}}
        onSignInAgain={() => {}}
        onDisconnect={() => {}}
      />,
    )
    expect(screen.getByRole('listitem').querySelector('svg')?.outerHTML).toBe(plug)
  })
})

describe('the control center’s parts', () => {
  it('hands a link’s button to a ref given as a function or an object', () => {
    const seen = vi.fn()
    const held = createRef<HTMLButtonElement>()
    render(
      <>
        <ControlLink title="Co-author" picture={null} onClick={() => {}} ref={seen} />
        <ControlLink title="Sounds" picture={null} onClick={() => {}} ref={held} />
      </>,
    )
    expect(seen).toHaveBeenCalledWith(screen.getByRole('button', { name: /Co-author/ }))
    expect(held.current).toBe(screen.getByRole('button', { name: /Sounds/ }))
  })

  it('says an agent needs you in the words it is given', () => {
    render(<ControlAgents agents={[{ id: 'codex', name: 'Codex', line: 'Signed out', tone: 'yours' }]} text={{ yours: 'waits on you' }} />)
    expect(screen.getByText(/waits on you/)).toBeInTheDocument()
  })
})

describe('a settings page', () => {
  it('heads a section without a lede by its title alone', () => {
    render(
      <SettingsLayout side={<nav>Sections</nav>} section="general" title="General">
        <p>Keep awake</p>
      </SettingsLayout>,
    )
    expect(screen.getByRole('heading', { name: 'General' })).toBeInTheDocument()
    expect(screen.getByText('Keep awake')).toBeInTheDocument()
  })
})
