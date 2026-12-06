import { cx } from '../../lib/dom/cx'
import { initialsOf } from '../AccountDoor/AccountDoor'
import s from './YourAccount.module.css'

export interface PersonPictureProps {
  name: string
  /** Their picture, as an address the window can show; their initials on the page's warm fill until they have one. */
  picture?: string | undefined
  size?: number
  /** Quieter, for an account signed out of without choosing to: plain whose it was. */
  faded?: boolean
  className?: string
}

/** The person's picture, round. */
export function PersonPicture({ name, picture, size = 32, faded = false, className }: PersonPictureProps) {
  const style = { width: size, height: size, fontSize: Math.round(size * 0.38) }
  const classes = cx(s.picture, faded && s.faded, className)
  return picture === undefined ? (
    <span className={classes} style={style} aria-hidden="true">
      {initialsOf(name)}
    </span>
  ) : (
    <img className={classes} style={style} src={picture} alt="" draggable={false} />
  )
}
