import { CloudAccountPanel } from '@althar/ui/screens'

import { useCloudSignIn } from '../../../shared/account/useCloudSignIn'

/**
 * Settings › Your account: the door's sign-in, later and in place, for whoever used Althar on this computer first; and
 * who is signed in, with signing out.
 */
export function AccountSection() {
  const account = useCloudSignIn()
  return (
    <CloudAccountPanel
      step={account.step}
      onSignIn={account.signIn}
      onOpenPage={account.openPage}
      onCancel={account.cancel}
      onSignOut={account.signOut}
    />
  )
}
