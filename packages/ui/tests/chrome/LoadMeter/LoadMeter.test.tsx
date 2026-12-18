import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { heldSteps, percent } from '../../../src/chrome/LoadMeter/load'
import { LoadMeter } from '../../../src/chrome/LoadMeter/LoadMeter'
import { LoadPeek } from '../../../src/chrome/LoadMeter/LoadPeek'
import { LOAD_IDLE } from '../../../src/fixtures/home/load'

/* How many of the CPU meter's steps are lit, Althar's part and the rest. */
const lit = (container: HTMLElement) => {
  const [cpu] = container.querySelectorAll('[aria-hidden="true"]')
  return cpu?.querySelectorAll('i[data-lit]').length ?? -1
}

describe('the load meter', () => {
  it('changes step only once the load is well past the middle between two', () => {
    // Held at none: a load just over the middle stays there; well over it, it lights one.
    expect(heldSteps(0.12, 5, 0)).toBe(0)
    expect(heldSteps(0.15, 5, 0)).toBe(1)
    // Held at one: back under the middle it stays; well under, it goes out.
    expect(heldSteps(0.09, 5, 1)).toBe(1)
    expect(heldSteps(0.05, 5, 1)).toBe(0)
    // A jump goes straight to its step; nothing held, it rounds.
    expect(heldSteps(0.9, 5, 1)).toBe(5)
    expect(heldSteps(0.5, 5, null)).toBe(3)
    expect(heldSteps(1.4, 5, null)).toBe(5)
  })

  it('holds its steps still through readings on the line between two', () => {
    const at = (cpu: number) => ({ ...LOAD_IDLE, cpu, work: 0 })
    const meter = render(<LoadMeter load={at(0.09)} />)
    expect(lit(meter.container)).toBe(0)
    meter.rerender(<LoadMeter load={at(0.12)} />)
    expect(lit(meter.container)).toBe(0)
    meter.rerender(<LoadMeter load={at(0.15)} />)
    expect(lit(meter.container)).toBe(1)
    meter.rerender(<LoadMeter load={at(0.1)} />)
    expect(lit(meter.container)).toBe(1)
    meter.rerender(<LoadMeter load={at(0.04)} />)
    expect(lit(meter.container)).toBe(0)
  })

  it('says swap under memory only where the computer has any, none in use said as nothing, never as 0%', () => {
    const without = render(<LoadPeek load={LOAD_IDLE} />)
    expect(without.queryByText('Swap')).toBeNull()
    without.unmount()
    const peek = render(<LoadPeek load={{ ...LOAD_IDLE, swap: { share: 0, used: '0 MB', total: '8 GB' } }} />)
    expect(peek.getByText('Swap')).toBeTruthy()
    expect(peek.getByText('0 MB of 8 GB')).toBeTruthy()
    expect(peek.queryByText('0%')).toBeNull()
  })

  it('keeps swap out of the bar', () => {
    const meter = render(<LoadMeter load={{ ...LOAD_IDLE, swap: { share: 0.5, used: '4 GB', total: '8 GB' } }} />)
    expect(meter.getByRole('button').getAttribute('aria-label')).toBe('CPU 7%, MEM 42%')
    expect(meter.container.textContent).toBe('CPUMEM')
  })

  it('rounds a share to a whole percent, within 0 to 100', () => {
    expect([percent(-0.1), percent(0.555), percent(2)]).toEqual([0, 56, 100])
  })
})

describe('a worker in the load peek', () => {
  it('says an update waits there, in place of Free and beside where else it stands', () => {
    const peek = render(
      <LoadPeek
        load={LOAD_IDLE}
        agents={null}
        workers={[
          { id: 'w1', name: 'hermes-box', state: 'free', agents: { running: 0, atOnce: 3 }, updateNext: true },
          { id: 'w2', name: 'athena', state: 'working', agents: { running: 2, atOnce: 3 }, updateNext: true },
          { id: 'w3', name: 'build-box', state: 'free', agents: { running: 0, atOnce: 3 } },
          // An older release says no number: at work all the same.
          { id: 'w4', name: 'old-box', state: 'working', updateNext: true },
          { id: 'w5', name: 'full-box', state: 'full', agents: { running: 0, atOnce: 3 }, updateNext: true },
          { id: 'w6', name: 'odd-box', state: 'unready', why: 'Claude Code couldn’t start', updateNext: true },
        ]}
      />,
    )
    expect(peek.getByText('Update next')).toBeTruthy()
    expect(peek.getByText('2 of 3 · Update next')).toBeTruthy()
    expect(peek.getByText('Free')).toBeTruthy()
    expect(peek.getByText('At work · Update next')).toBeTruthy()
    expect(peek.getByText('Full · Update next')).toBeTruthy()
    expect(peek.getByText('Not ready · Update next')).toBeTruthy()
  })
})
