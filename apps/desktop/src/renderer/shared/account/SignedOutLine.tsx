import { SignInEnds } from '@althar/ui/chrome'
import { yourAccountText as t } from '@althar/ui/screens'
import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { useState } from 'react'

import { canCall } from '../../data/client'
import { usePress } from '../../data/press'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { useWorkspaceName } from '../words/workspaceName'
import { CLOUD_SIGN_IN } from './useCloudSignIn'

/**
 * Signed out of Althar without choosing to, wherever the window is: the bar's one line, as an agent's sign-in that
 * ended has, saying why. Sign in again opens Settings › Your account with the sign-in started; put aside, it goes, and
 * the account still says it. Only in this computer's own window, whose account it is.
 */
export function SignedOutLine() {
  const { client } = useServices()
  const workspace = useWorkspaceName()
  const navigate = useNavigate()
  const press = usePress()
  const own = !workspace.remote && canCall(client, 'GetCloudAccount')
  const account = useQuery({ ...reads(client).cloudAccount(), enabled: own }).data
  const [aside, setAside] = useState(false)
  const ended = own && account?.person === null ? account.ended : undefined
  if (ended === undefined || ended.aside || aside) return null
  const why = ended.why === 'unknown' ? undefined : ended.why
  return (
    <SignInEnds
      whose="Althar"
      onSignIn={() => void navigate({ to: '/settings/$section', params: { section: 'account' }, search: { signIn: CLOUD_SIGN_IN } })}
      onDismiss={() =>
        void press({
          show: () => setAside(true),
          send: () => client.putCloudEndingAside({}),
          back: () => setAside(false),
        })
      }
      text={{ ended: () => (why === undefined ? t.barShort : t.barWhy[why]), endedShort: t.barShort, signIn: t.signInAgain }}
    />
  )
}
