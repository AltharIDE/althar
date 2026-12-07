import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import s from './LiveDot.module.css'

export type LiveDotProps = RootProps<
  'span',
  {
    /** ping: a ring goes out from it, slowly. For something listening or running. */
    ping?: boolean
    /** Faster, for a moment: something just arrived. */
    urgent?: boolean
    /** Breathing and a size smaller: new things waiting, below. */
    pulse?: boolean
    /** Violet, not cobalt: something waits on you. The only dot that asks to be seen. */
    signal?: boolean
  }
>

/**
 * Something live: running, or listening. Cobalt, and decoration only: the words beside it say what is live. Running
 * stays still, so it doesn't pull the eye; a violet one, for what waits on you, rings only where asked.
 */
export function LiveDot({ ping = false, urgent = false, pulse = false, signal = false, className, ...rest }: LiveDotProps) {
  return (
    <span
      className={cx(s.dot, signal && s.signal, ping && s.ping, urgent && s.urgent, pulse && s.pulse, className)}
      aria-hidden="true"
      {...rest}
    />
  )
}
