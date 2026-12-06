import { useState } from 'react'

import { Button } from '@althar/ui/primitives'

import { messageOf } from '../../data/client'
import { useServices } from '../../data/Services'

/*
 * What a trusted review bot found after its pull request's rounds ran out waits for the person (code-hosts § Review and
 * triage bots): Let the lead take another sends it, Leave them lets it go. Each answers at once, from the press: the
 * line says what was chosen until its task's card stops holding them, and goes back to its buttons, saying why, where the
 * answer didn't go through (the UI is instant).
 */

export const botHoldText = {
  again: 'Let the lead take another',
  leave: 'Leave them',
  sent: 'Sent to the lead.',
  left: 'Left.',
}

export function BotHoldButtons({ taskId, hold }: { taskId: string; hold: string }) {
  const { client, cache } = useServices()
  const [answered, setAnswered] = useState<'again' | 'leave' | null>(null)
  const [error, setError] = useState<string | null>(null)
  const answer = (how: 'again' | 'leave') => {
    setError(null)
    setAnswered(how)
    client.answerBotHold({ taskId, hold, answer: how }).then(
      () => void cache.invalidateQueries({ queryKey: ['board'] }),
      (failure: unknown) => {
        setAnswered(null)
        setError(messageOf(failure))
        // The hold may have changed, or gone: the card is drawn again from what is now.
        void cache.invalidateQueries({ queryKey: ['board'] })
      },
    )
  }
  if (answered !== null) return <span>{answered === 'again' ? botHoldText.sent : botHoldText.left}</span>
  return (
    <>
      {error !== null && <span role="alert">{error}</span>}
      <Button size="small" variant="signal" onClick={() => answer('again')}>
        {botHoldText.again}
      </Button>
      <Button size="small" onClick={() => answer('leave')}>
        {botHoldText.leave}
      </Button>
    </>
  )
}
