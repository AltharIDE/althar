import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import { expect, fn, userEvent, within } from 'storybook/test'

import { AccountDoor, type AccountDoorProps, type AccountDoorStep } from './AccountDoor'

/* The first screen of a first run: the two ways in and why to sign in; the code, as it waits, runs out or is stopped; and signed in. */

const PERSON = { name: 'Mara Okafor', email: 'mara@kestrel.dev' }

const meta = {
  title: 'Screens/AccountDoor',
  component: AccountDoor,
  parameters: { layout: 'fullscreen' },
  decorators: [(Story) => <div style={{ height: '100vh', minHeight: 680, display: 'flex' }}>{Story()}</div>],
  args: {
    step: { kind: 'door' },
    onLocal: fn(),
    onSignIn: fn(),
    onOpenPage: fn(),
    onCancel: fn(),
    onContinue: fn(),
  },
} satisfies Meta<typeof AccountDoor>
export default meta
type Story = StoryObj<typeof meta>

/** The two ways in, and what an account brings beside them. */
export const Door: Story = {
  play: async ({ args, canvasElement }) => {
    const page = within(canvasElement)
    await userEvent.click(page.getByRole('button', { name: /Use Althar on this Mac/ }))
    await expect(args.onLocal).toHaveBeenCalledOnce()
    await userEvent.click(page.getByRole('button', { name: /Sign in to Althar/ }))
    await expect(args.onSignIn).toHaveBeenCalledOnce()
  },
}

/** Pressed Sign in: the card turns at once, its cells held while the cloud is asked. */
export const Starting: Story = { args: { step: { kind: 'starting' } } }

/** The code, waiting on the browser. */
export const Code: Story = { args: { step: { kind: 'code', code: 'KX4-27Q', left: '9:41' } } }

export const RanOut: Story = { args: { step: { kind: 'ranOut', code: 'KX4-27Q' } } }

/** The person said in the browser that the code didn't match. */
export const Stopped: Story = { args: { step: { kind: 'stopped' } } }

export const Failed: Story = {
  args: { step: { kind: 'failed', said: 'Althar couldn’t reach Althar Cloud. Check your connection, and try again.' } },
}

export const SignedIn: Story = { args: { step: { kind: 'signedIn', ...PERSON } } }

/** A narrow window: the two ways in over what an account brings, scrolling. */
export const Narrow: Story = {
  decorators: [(Story) => <div style={{ width: 720, height: 720, display: 'flex' }}>{Story()}</div>],
}

/* As the window keeps it: the door, the code, then signed in once its page is opened, as the browser would confirm. */
function Walk(props: AccountDoorProps) {
  const [step, setStep] = useState<AccountDoorStep>({ kind: 'door' })
  return (
    <AccountDoor
      {...props}
      step={step}
      onSignIn={() => setStep({ kind: 'code', code: 'KX4-27Q', left: '10:00' })}
      onCancel={() => setStep({ kind: 'door' })}
      onOpenPage={() => setStep({ kind: 'signedIn', ...PERSON })}
    />
  )
}

/** Through it: the door, the code, the browser's confirmation, signed in. */
export const Through: Story = { render: (args) => <Walk {...args} /> }
