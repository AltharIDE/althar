import { AccountCard, yourAccountText as t } from '@althar/ui/screens'
import { useQuery } from '@tanstack/react-query'

import { reads } from '../../../data/reads'
import { useServices } from '../../../data/Services'

/**
 * Who the person is, a card above everything on Settings' side, in this computer's own window: pressed, the account's
 * page. Signed out, the way in; signed out without choosing to, who it was, quieter, with the dot of something to do.
 */
export function YourAccountCard({ current, onOpen }: { current: boolean; onOpen: () => void }) {
  const { client } = useServices()
  const account = useQuery(reads(client).cloudAccount()).data
  if (account === undefined) return null
  const { person, ended } = account
  const line =
    person === null ? (ended === undefined ? t.orMake : t.signedOut) : person.handle === undefined ? person.email : `@${person.handle}`
  const shown = person ?? ended?.person
  return (
    <AccountCard
      person={shown === undefined ? undefined : { name: shown.name, picture: shown.picture }}
      line={line}
      faded={person === null && ended !== undefined}
      attention={person === null && ended !== undefined ? t.signInAgain : undefined}
      current={current}
      onOpen={onOpen}
    />
  )
}
