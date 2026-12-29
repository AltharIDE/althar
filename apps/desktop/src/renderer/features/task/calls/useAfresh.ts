import { useState } from 'react'

/** The answers to a card that didn't go through: how many, and what the person wrote with the last. */
export interface Refused {
  readonly times: number
  readonly note?: string
}

/**
 * Follows the answers to a task's cards, and counts those that don't go
 * through, by the card: the kit's keeps an answer once given, the runtime
 * only once it took it, so the card starts afresh with each, to be answered
 * again. What the person wrote with it is there again to send.
 */
export const useAfresh = () => {
  const [refused, setRefused] = useState<ReadonlyMap<string, Refused>>(new Map())
  const follow = (card: string, went: unknown, note?: string) =>
    void Promise.resolve(went).then((through) => {
      if (through !== false) return
      setRefused((now) => new Map(now).set(card, { times: (now.get(card)?.times ?? 0) + 1, ...(note ? { note } : {}) }))
    })
  /** A card's key: another once it starts afresh. */
  const keyOf = (card: string) => `${card}:${refused.get(card)?.times ?? 0}`
  // oxlint-disable-next-line althar/press-at-once -- The kit's card shows the answer from the press; this only counts one that didn't go through.
  return { refused, keyOf, follow }
}
