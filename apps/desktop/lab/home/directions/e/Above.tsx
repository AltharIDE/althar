import { BigMark, type BigMarkKind } from './BigMark'
import s from './Above.module.css'

/*
 * What stands over E's composer: nothing; a greeting by the time of day (F); or Althar's mark, large, drafted (U and
 * its takes) or as a window onto Althar's light (Y and its takes).
 */

export type AboveKind = 'none' | 'greeting' | BigMarkKind

/** The person, as the greeting says them. */
const NAME = 'Balázs'

const greeting = (now: Date) => {
  const hour = now.getHours()
  return hour >= 5 && hour < 12 ? 'Good morning' : hour >= 12 && hour < 18 ? 'Good afternoon' : 'Good evening'
}

export function Above({ kind }: { kind: AboveKind }) {
  if (kind === 'none') return null
  if (kind === 'greeting')
    return (
      <h1 className={s.greeting}>
        {greeting(new Date())}, {NAME}
      </h1>
    )
  return <BigMark kind={kind} />
}
