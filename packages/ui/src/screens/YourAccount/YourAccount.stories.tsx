import type { Meta, StoryObj } from '@storybook/react-vite'
import { fireEvent, fn, within } from 'storybook/test'

import { Button } from '../../primitives/Button/Button'
import { SettingsLayout } from '../../setup/SettingsLayout/SettingsLayout'
import { SettingsNav } from '../../setup/SettingsNav/SettingsNav'
import { SignInCode } from '../AccountDoor/SignInCode'
import { AccountCard } from './AccountCard'
import { DeleteAccount, DeleteAccountDialog, DeletionBanner } from './DeleteAccount'
import { ProfileHead } from './ProfileHead'
import { SignedInPlaces } from './SignedInPlaces'
import { SignInHero } from './SignInHero'
import { SignInWays } from './SignInWays'
import { yourAccountText as t } from './yourAccountText'

/* Settings › Your account, as the desktop puts its parts together: the card on top of the side, and the account's page. */

/** A picture, as the cloud serves one: drawn, so the story needs nothing from outside. */
const PICTURE = `data:image/svg+xml;utf8,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 80"><rect width="80" height="80" fill="#c9b79c"/><circle cx="58" cy="24" r="10" fill="#f3e6c8"/><path d="M0 62 Q22 40 44 56 T80 50 V80 H0Z" fill="#6f7d5a"/><path d="M0 70 Q30 56 80 68 V80 H0Z" fill="#4c5a3e"/></svg>',
)}`

const MARA = { name: 'Mara Okafor', handle: 'mara', picture: PICTURE }

type State = 'signedIn' | 'scheduled' | 'deleting' | 'confirming' | 'signedOut' | 'code' | 'ended'

function Page({ state }: { state: State }) {
  const signedIn = state === 'signedIn' || state === 'scheduled' || state === 'deleting' || state === 'confirming'
  return (
    <div style={{ height: '100vh' }}>
      <SettingsLayout
        section="account"
        title="Your account"
        {...(state === 'scheduled' ? { banner: <DeletionBanner on="5 January" onCancel={fn()} /> } : {})}
        side={
          <>
            <AccountCard
              {...(signedIn || state === 'ended' ? { person: { name: MARA.name, picture: MARA.picture } } : {})}
              line={signedIn ? '@mara' : state === 'ended' ? t.signedOut : t.orMake}
              faded={state === 'ended'}
              {...(state === 'ended' ? { attention: t.signInAgain } : {})}
              current
              onOpen={fn()}
            />
            <SettingsNav
              label="Settings"
              groups={[
                [
                  { id: 'agents', title: 'Agents', icon: 'agents' },
                  { id: 'code-hosts', title: 'Code hosts and trackers', icon: 'plug' },
                ],
                [
                  { id: 'this-mac', title: 'Work on this Mac', icon: 'computer' },
                  { id: 'notifications', title: 'Notifications', icon: 'bell' },
                ],
                [{ id: 'about', title: 'About Althar', icon: 'info' }],
              ]}
              value="account"
              onChange={fn()}
            />
          </>
        }
      >
        {signedIn ? (
          <>
            <ProfileHead person={MARA} onName={fn()} onHandle={fn()} onChoosePicture={fn()} onRemovePicture={fn()} />
            <SignInWays
              ways={[
                { id: 'cred_1', kind: 'passkey', title: 'iCloud Keychain', note: 'Added 2 December' },
                { id: 'email', kind: 'email', title: t.codeByEmail, note: 'mara@kestrel.dev' },
                { id: 'github', kind: 'github', title: 'GitHub', note: 'Linked 2 December' },
                { id: 'google', kind: 'google', title: 'Google', note: 'Linked 9 December' },
                { id: 'apple', kind: 'apple', title: 'Apple', note: 'Linked 9 December' },
              ]}
              onRemove={fn()}
              onAddPasskey={fn()}
            />
            <SignedInPlaces
              places={[
                { id: 'ses_1', kind: 'here', title: 'Mara’s MacBook Pro', note: 'This Mac · Signed in 2 December' },
                { id: 'ses_2', kind: 'app', title: 'build-box', note: 'Last seen 3h ago · signed in with a code by email' },
                { id: 'ses_3', kind: 'browser', title: 'In a browser', note: 'Last seen 12m ago · signed in with a passkey' },
              ]}
              onSignOutHere={fn()}
              onSignOut={fn()}
            />
            {state !== 'scheduled' && <DeleteAccount onDelete={fn()} />}
            {(state === 'deleting' || state === 'confirming') && (
              <DeleteAccountDialog
                stage={state === 'deleting' ? 'ask' : 'confirm'}
                handle="mara"
                on="5 January 2027"
                onDelete={fn()}
                onOpenPage={fn()}
                onClose={fn()}
              />
            )}
          </>
        ) : (
          <SignInHero
            {...(state === 'ended' ? { person: { name: MARA.name, picture: MARA.picture } } : {})}
            title={state === 'code' ? t.finish : state === 'ended' ? t.why.elsewhere : t.signInTitle}
            line={state === 'code' ? t.finishLine : state === 'ended' ? t.stillWork : t.signInLine}
          >
            {state === 'code' ? (
              <SignInCode compact code="KX4-27Q" left="9:41" onOpenPage={fn()} onCancel={fn()} onNewCode={fn()} />
            ) : (
              <Button icon="external" onClick={fn()}>
                {state === 'ended' ? t.signInAgain : t.signIn}
              </Button>
            )}
          </SignInHero>
        )}
      </SettingsLayout>
    </div>
  )
}

const meta = {
  title: 'Screens/YourAccount',
  component: Page,
  parameters: { layout: 'fullscreen' },
  args: { state: 'signedIn' },
} satisfies Meta<typeof Page>
export default meta
type Story = StoryObj<typeof meta>

export const SignedIn: Story = {}
/** A picture held over the person's own, to be dropped there: it says it changes it. */
export const PictureHeldOver: Story = {
  play: async ({ canvasElement }) => {
    const picture = within(canvasElement).getByRole('button', { name: 'Change your picture' })
    const dataTransfer = { types: ['Files'], files: [new File(['<svg xmlns="http://www.w3.org/2000/svg"/>'], 'me.svg')] }
    await fireEvent.dragOver(picture, { dataTransfer })
  },
}
export const DeletionScheduled: Story = { args: { state: 'scheduled' } }
export const Deleting: Story = { args: { state: 'deleting' } }
export const ConfirmingItsYou: Story = { args: { state: 'confirming' } }
export const SignedOut: Story = { args: { state: 'signedOut' } }
export const SigningIn: Story = { args: { state: 'code' } }
export const SignedOutElsewhere: Story = { args: { state: 'ended' } }
