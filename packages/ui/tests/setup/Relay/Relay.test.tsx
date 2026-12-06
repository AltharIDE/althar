import { render, screen } from '@testing-library/react'
import { userEvent } from 'storybook/test'
import { describe, expect, it, vi } from 'vitest'

import { RelayBand, RelayCard, RelayOffer, type RelayStage } from '../../../src/setup/Relay/Relay'
import { RelayWire } from '../../../src/setup/Relay/RelayWire'

/*
 * Reach this computer from anywhere, wherever the person meets it: its switch only signed in; what went wrong said with
 * what still works and the one way on; the band and Pair a phone's line acting in place and saying nothing once on.
 */

const here = { name: 'MacBook Pro', where: 'mara-mbp.local' }
const handlers = () => ({ onTurnOn: vi.fn(), onSignIn: vi.fn(), onNewKey: vi.fn() })

describe('the relay’s card on the account', () => {
  it('has a switch only where someone is signed in here', () => {
    const signedOut: ReadonlyArray<RelayStage> = [{ kind: 'out' }, { kind: 'lapsed' }, { kind: 'removed' }]
    for (const stage of signedOut) {
      const { unmount } = render(<RelayCard stage={stage} here={here} onChange={vi.fn()} onNewKey={vi.fn()} />)
      expect(screen.queryByRole('switch')).toBeNull()
      unmount()
    }
    render(<RelayCard stage={{ kind: 'on' }} here={here} onChange={vi.fn()} onNewKey={vi.fn()} />)
    expect(screen.getByRole('switch', { name: 'Reach this Mac from anywhere' })).toHaveAttribute('aria-checked', 'true')
  })

  it('says what still works where it stopped with the sign-in', () => {
    render(<RelayCard stage={{ kind: 'lapsed' }} here={here} onChange={vi.fn()} onNewKey={vi.fn()} />)
    expect(screen.getByText('Stopped when your sign-in here ran out. Phones on its Wi-Fi still reach it.')).toBeVisible()
  })

  it('turns on and off by its switch, and a copied key is shut out by a new one', async () => {
    const onChange = vi.fn()
    const onNewKey = vi.fn()
    const { rerender } = render(<RelayCard stage={{ kind: 'off' }} here={here} onChange={onChange} onNewKey={onNewKey} />)
    await userEvent.click(screen.getByRole('switch'))
    expect(onChange).toHaveBeenCalledWith(true)
    rerender(<RelayCard stage={{ kind: 'copied' }} here={here} onChange={onChange} onNewKey={onNewKey} />)
    expect(screen.getByRole('alert')).toHaveTextContent('Another computer is using this Mac’s relay key')
    expect(screen.getByRole('alert')).toHaveTextContent('Nobody got in with it')
    await userEvent.click(screen.getByRole('button', { name: 'Make a new key' }))
    expect(onNewKey).toHaveBeenCalled()
  })

  it('says a phone’s miss from away only while it’s off', () => {
    const missed = { name: 'Mara’s iPhone', when: 'today at 08:12' }
    const { rerender } = render(<RelayCard stage={{ kind: 'off' }} missed={missed} here={here} onChange={vi.fn()} onNewKey={vi.fn()} />)
    expect(screen.getByText('Mara’s iPhone couldn’t reach it away from its Wi-Fi, today at 08:12.')).toBeVisible()
    rerender(<RelayCard stage={{ kind: 'connecting' }} missed={missed} here={here} onChange={vi.fn()} onNewKey={vi.fn()} />)
    expect(screen.queryByText(/couldn’t reach it away/)).toBeNull()
    expect(screen.getByText('Connecting to the relay…')).toBeVisible()
  })

  it('hides its drawing from assistive technology: the words say it', () => {
    const { container } = render(
      <RelayCard stage={{ kind: 'on' }} here={here} phone="Mara’s iPhone" onChange={vi.fn()} onNewKey={vi.fn()} />,
    )
    const drawing = container.querySelector('[aria-hidden="true"]')
    expect(drawing).not.toBeNull()
    expect(drawing).toHaveTextContent('Mara’s iPhone')
    expect(screen.getByRole('region', { name: 'Reach this Mac from anywhere' })).toBeVisible()
  })
})

describe('the wire', () => {
  it('draws a worker at its far end where a worker is what reaches it, and a phone otherwise', () => {
    const { container, rerender } = render(<RelayWire stage="off" here={here} far="worker" />)
    expect(container).toHaveTextContent('Your worker')
    expect(container).toHaveTextContent('On its network only')
    rerender(<RelayWire stage="on" here={here} far="worker" />)
    expect(container).toHaveTextContent('Anywhere')
    rerender(<RelayWire stage="off" here={here} phone="Mara’s iPhone" />)
    expect(container).toHaveTextContent('Mara’s iPhone')
    expect(container).toHaveTextContent('On its Wi-Fi only')
  })
})

describe('the band at the head of Computers', () => {
  it('turns it on in place, and signs in in place, its code under it', async () => {
    const on = handlers()
    const { rerender } = render(<RelayBand stage={{ kind: 'off' }} here={here} {...on} />)
    await userEvent.click(screen.getByRole('button', { name: 'Reach it from anywhere' }))
    expect(on.onTurnOn).toHaveBeenCalled()
    rerender(<RelayBand stage={{ kind: 'out' }} here={here} {...on} />)
    await userEvent.click(screen.getByRole('button', { name: 'Sign in' }))
    expect(on.onSignIn).toHaveBeenCalled()
    // While the code waits, it's under the band, and Sign in isn't offered twice.
    rerender(<RelayBand stage={{ kind: 'out' }} here={here} {...on} under={<span>KX4-27Q</span>} />)
    expect(screen.getByText('KX4-27Q')).toBeVisible()
    expect(screen.queryByRole('button', { name: 'Sign in' })).toBeNull()
  })

  it('once on, says so slimly and where its setting is', async () => {
    const onAccount = vi.fn()
    render(<RelayBand stage={{ kind: 'on' }} here={here} {...handlers()} onAccount={onAccount} />)
    expect(screen.getByText('This Mac is reachable from anywhere')).toBeVisible()
    await userEvent.click(screen.getByRole('button', { name: 'In your account' }))
    expect(onAccount).toHaveBeenCalled()
  })
})

describe('Pair a phone’s line', () => {
  it('offers the relay where it isn’t on, and says nothing once it is', () => {
    const { rerender, container } = render(<RelayOffer stage={{ kind: 'out' }} {...handlers()} />)
    expect(screen.getByText('Sign in, and your phone reaches this Mac away from its Wi-Fi too. Free.')).toBeVisible()
    rerender(<RelayOffer stage={{ kind: 'lapsed' }} {...handlers()} />)
    expect(screen.getByRole('button', { name: 'Sign in again' })).toBeVisible()
    rerender(<RelayOffer stage={{ kind: 'on' }} {...handlers()} />)
    expect(container.textContent).toBe('')
  })

  it('speaks of a worker at the foot of Add a worker', () => {
    const { rerender } = render(<RelayOffer at="worker" stage={{ kind: 'out' }} {...handlers()} />)
    expect(screen.getByText('Sign in, and a worker away from this Mac’s network reaches it through Althar’s relay. Free.')).toBeVisible()
    rerender(<RelayOffer at="worker" stage={{ kind: 'off' }} {...handlers()} />)
    expect(screen.getByText('Only a worker on this Mac’s network reaches it.')).toBeVisible()
  })

  it('turned on from it, says so once it’s on, rather than vanishing under the press', async () => {
    const on = handlers()
    const { rerender } = render(<RelayOffer stage={{ kind: 'off' }} {...on} />)
    await userEvent.click(screen.getByRole('button', { name: 'Reach it from anywhere' }))
    expect(on.onTurnOn).toHaveBeenCalled()
    rerender(<RelayOffer stage={{ kind: 'connecting' }} {...on} />)
    expect(screen.getByText('Connecting to the relay…')).toBeVisible()
    rerender(<RelayOffer stage={{ kind: 'on' }} {...on} />)
    expect(screen.getByText('Reachable from anywhere')).toBeVisible()
  })
})
