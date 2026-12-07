import type { RefObject } from 'react'

import type { Dictation } from '@althar/ui/composer'
import { SelectedWords } from '@althar/ui/thread'

import type { Composer } from './useComposer'

/**
 * Words an agent said, selected in a conversation's thread (`within`): Quote
 * over them, or Q, puts them in its composer at once, quoted ahead of where
 * its caret was (useComposer's `quote`), and the coordinator's offers Ask in
 * an aside beside it. Not while dictation writes into the composer: what is
 * said lands where its caret was, and the field is its own until it is done.
 */
export function QuoteSelected({
  within,
  composer,
  dictation,
  onAsk,
}: {
  readonly within: RefObject<HTMLElement | null>
  readonly composer: Pick<Composer, 'quote'>
  /** The composer's dictation, where it has one. */
  readonly dictation: Pick<Dictation, 'elapsed' | 'busy'> | undefined
  /** Starts an aside about the words: the coordinator's conversation. */
  readonly onAsk?: (words: string) => void
}) {
  const dictating = dictation !== undefined && (dictation.elapsed !== null || dictation.busy === true)
  return <SelectedWords within={within} {...(dictating ? {} : { onQuote: composer.quote })} {...(onAsk === undefined ? {} : { onAsk })} />
}
