import { Icon, type IconName } from '../../foundations/Icon/Icon'
import s from './Said.module.css'

/*
 * What the window says of what the person just pressed, in a line at its foot that goes by itself: Link copied. Said at
 * once, as the press is made, and read out where it shows (`role="status"`). Not a problem: a problem is `Problem`, in
 * its place.
 */

export interface SaidProps {
  /** What it says, in a few words. */
  children: string
  icon?: IconName
  /** It didn't happen: said in the warm ink, for a press that failed and was taken back. */
  failed?: boolean
}

export function Said({ children, icon = 'check', failed = false }: SaidProps) {
  return (
    <div className={s.said} role="status" data-failed={failed || undefined}>
      <Icon name={failed ? 'problem' : icon} size={13} />
      <span>{children}</span>
    </div>
  )
}
