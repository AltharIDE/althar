import type { Meta, StoryObj } from '@storybook/react-vite'
import { type ReactNode, useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { SignInCode } from '../../screens/AccountDoor/SignInCode'
import { RelayBand, RelayCard, RelayOffer, type RelayStage } from './Relay'

/** Reach this computer from anywhere: its card on the account, the band at the head of Computers, and Pair a phone's line. */
const meta = {
  title: 'Setup/Relay',
  component: RelayCard,
  parameters: { layout: 'padded' },
  args: {
    stage: { kind: 'on' },
    here: { name: 'MacBook Pro', where: 'mara-mbp.local' },
    phone: 'Mara’s iPhone',
    onChange: fn(),
    onNewKey: fn(),
  },
  render: (args) => (
    <div style={{ maxWidth: 720 }}>
      <RelayCard {...args} />
    </div>
  ),
} satisfies Meta<typeof RelayCard>
export default meta
type Story = StoryObj<typeof meta>

/** On: the link inked in cobalt, work travelling along it, the phone reached anywhere. */
export const On: Story = {}

/** Off: pencilled; a press of the switch turns it on. */
export const Off: Story = {
  args: { stage: { kind: 'off' } },
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('switch', { name: 'Reach this Mac from anywhere' }))
    await expect(args.onChange).toHaveBeenCalledWith(true)
  },
}

/** Off, after a paired phone couldn't reach it from away: said once, under the switch that would have let it. */
export const OffAfterAMiss: Story = {
  args: { stage: { kind: 'off' }, missed: { name: 'Mara’s iPhone', when: 'today at 08:12' } },
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Mara’s iPhone couldn’t reach it away from its Wi-Fi, today at 08:12.')).toBeVisible()
  },
}

/** Connecting: marching from this Mac to the relay. */
export const Connecting: Story = { args: { stage: { kind: 'connecting' } } }

/** Connecting, with the relay unreached from this network: it says so, and keeps trying. */
export const ConnectingUnreached: Story = {
  args: { stage: { kind: 'connecting', problem: 'Althar’s relay can’t be reached from this network. It keeps trying.' } },
}

/** Signed out, never on: what it comes with; the account's sign-in above is the press. */
export const SignedOut: Story = { args: { stage: { kind: 'out' } } }

/** The pass lapsed with the sign-in here: stopped, its own network as it was. */
export const Lapsed: Story = { args: { stage: { kind: 'lapsed' } } }

/** This Mac unlinked from the account elsewhere. */
export const Removed: Story = { args: { stage: { kind: 'removed' } } }

/** Another computer linked with a copy of its key: the link broken in red, and Make a new key. */
export const KeyCopied: Story = {
  args: { stage: { kind: 'copied' } },
  play: async ({ canvasElement, args }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Make a new key' }))
    await expect(args.onNewKey).toHaveBeenCalled()
  },
}

/** Refused for another reason, in its words. */
export const Stopped: Story = {
  args: { stage: { kind: 'stopped', problem: 'Althar Cloud refused this computer’s pass. Turn it off and on again, or sign in again.' } },
}

/** No phone paired yet: the far end is "Your phone", pencilled. */
export const NoPhone: Story = { args: { stage: { kind: 'off' }, phone: undefined } }

/** A narrow window: the three by their marks. */
export const Narrow: Story = {
  render: (args) => (
    <div style={{ maxWidth: 420 }}>
      <RelayCard {...args} />
    </div>
  ),
}

/* ---- the band at the head of Computers ------------------------------------------------ */

const bandArgs = {
  here: { name: 'This Mac' },
  phone: 'Mara’s iPhone',
  onTurnOn: fn(),
  onSignIn: fn(),
  onNewKey: fn(),
  onAccount: fn(),
}
const Band = ({ stage, missed, under }: { stage: RelayStage; missed?: { name: string; when: string }; under?: ReactNode }) => (
  <div style={{ maxWidth: 900 }}>
    <RelayBand {...bandArgs} stage={stage} missed={missed} under={under} />
  </div>
)

/** Computers, off: one press turns it on, there. */
export const BandOff: Story = {
  render: () => <Band stage={{ kind: 'off' }} />,
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Reach it from anywhere' }))
    await expect(bandArgs.onTurnOn).toHaveBeenCalled()
  },
}

/** Computers, after a phone's miss from away. */
export const BandMissed: Story = {
  render: () => <Band stage={{ kind: 'off' }} missed={{ name: 'Mara’s iPhone', when: 'today at 08:12' }} />,
}

/** Computers, signed out: Sign in, whose code the app puts under it. */
export const BandSignedOut: Story = { render: () => <Band stage={{ kind: 'out' }} /> }

/** Computers, signing in: the code to enter stands under it, in Sign in's place. */
export const BandSigningIn: Story = {
  render: () => (
    <Band
      stage={{ kind: 'out' }}
      under={<SignInCode compact code="KX4-27Q" left="9:41" onOpenPage={fn()} onCancel={fn()} onNewCode={fn()} />}
    />
  ),
}

/** Computers, lapsed: Sign in again. */
export const BandLapsed: Story = { render: () => <Band stage={{ kind: 'lapsed' }} /> }

/** Computers, on: slim, with where the setting is. */
export const BandOn: Story = { render: () => <Band stage={{ kind: 'on' }} /> }

/** Computers, a copied key. */
export const BandKeyCopied: Story = { render: () => <Band stage={{ kind: 'copied' }} /> }

/** Computers in a narrow window: the drawing over the words. */
export const BandNarrow: Story = {
  render: () => (
    <div style={{ maxWidth: 520 }}>
      <RelayBand {...bandArgs} stage={{ kind: 'off' }} />
    </div>
  ),
}

/* ---- Pair a phone's line --------------------------------------------------------------- */

const offerArgs = { onTurnOn: fn(), onSignIn: fn(), onNewKey: fn() }
const Offer = ({ stage }: { stage: RelayStage }) => (
  <div style={{ maxWidth: 620 }}>
    <RelayOffer {...offerArgs} stage={stage} />
  </div>
)

/** Pairing while signed out: one line, and Sign in. */
export const OfferSignedOut: Story = {
  render: () => <Offer stage={{ kind: 'out' }} />,
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Sign in' }))
    await expect(offerArgs.onSignIn).toHaveBeenCalled()
  },
}

/** Pairing with the relay off: Reach it from anywhere, there and then. */
export const OfferOff: Story = { render: () => <Offer stage={{ kind: 'off' }} /> }

/** Pairing with a copied key. */
export const OfferKeyCopied: Story = { render: () => <Offer stage={{ kind: 'copied' }} /> }

/** Pairing with the relay on: nothing more to say here. */
export const OfferOn: Story = {
  render: () => <Offer stage={{ kind: 'on' }} />,
  play: async ({ canvasElement }) => {
    await expect(canvasElement.textContent).toBe('')
  },
}

/** Pairing's line as the app keeps it: on once pressed. */
function TurningOn() {
  const [on, setOn] = useState(false)
  return (
    <div style={{ maxWidth: 620 }}>
      <RelayOffer {...offerArgs} stage={{ kind: on ? 'on' : 'off' }} onTurnOn={() => setOn(true)} />
    </div>
  )
}

/** Pairing, turned on there and then: it says so once it is. */
export const OfferTurnedOn: Story = {
  render: () => <TurningOn />,
  play: async ({ canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole('button', { name: 'Reach it from anywhere' }))
    await expect(within(canvasElement).queryByRole('button')).toBeNull()
  },
}

/** Adding a worker with the relay off: a worker away from this Mac's network reaches it once it's on. */
export const OfferWorkerOff: Story = {
  render: () => (
    <div style={{ maxWidth: 620 }}>
      <RelayOffer {...offerArgs} at="worker" stage={{ kind: 'off' }} />
    </div>
  ),
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByText('Only a worker on this Mac’s network reaches it.')).toBeVisible()
  },
}
