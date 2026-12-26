import type { Meta, StoryObj } from '@storybook/react-vite'
import { fn } from 'storybook/test'

import { CloudAccountPanel } from './CloudAccountPanel'

/* Settings › Your account: signing in later, in place, as the door does; and signed in. */

const meta = {
  title: 'Screens/AccountDoor/CloudAccountPanel',
  component: CloudAccountPanel,
  decorators: [(Story) => <div style={{ maxWidth: 900, padding: 24 }}>{Story()}</div>],
  args: { step: { kind: 'door' }, onSignIn: fn(), onOpenPage: fn(), onCancel: fn(), onSignOut: fn() },
} satisfies Meta<typeof CloudAccountPanel>
export default meta
type Story = StoryObj<typeof meta>

export const SignedOut: Story = {}

export const Code: Story = { args: { step: { kind: 'code', code: 'KX4-27Q', left: '9:41' } } }

export const RanOut: Story = { args: { step: { kind: 'ranOut', code: 'KX4-27Q' } } }

/** The person said in the browser that the code didn’t match: it stopped, and starts again from here. */
export const Stopped: Story = { args: { step: { kind: 'stopped' } } }

/** The sign-in couldn't start: why, and the press again. */
export const Failed: Story = { args: { step: { kind: 'failed', said: 'Althar’s account service didn’t answer.' } } }

export const SignedIn: Story = { args: { step: { kind: 'signedIn', name: 'Mara Okafor', email: 'mara@kestrel.dev' } } }
