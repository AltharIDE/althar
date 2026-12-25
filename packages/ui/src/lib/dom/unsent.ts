import { useState } from 'react'

/** What sending the person's words answers: false where they didn't go through. */
export type Went = void | Promise<unknown>

/** Does `then` where what was sent didn't go through. */
export const whereRefused = (went: Went, then: () => void) =>
  void Promise.resolve(went).then((through) => {
    if (through === false) then()
  })

/** The person's words that didn't go through, there to send again: `follow` watches those sent, and lets go of the last. */
export function useUnsent() {
  const [unsent, setUnsent] = useState<string | undefined>(undefined)
  const follow = (words: string, went: Went) => {
    setUnsent(undefined)
    whereRefused(went, () => setUnsent(words))
  }
  return [unsent, follow] as const
}
