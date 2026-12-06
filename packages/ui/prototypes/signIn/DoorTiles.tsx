import { HalftoneMark } from '../../src/foundations/HalftoneMark/HalftoneMark'
import { Icon } from '../../src/foundations/Icon/Icon'
import s from './lab.module.css'
import { INVITE, words } from './signIn'

/**
 * The two ways in, each a whole tile, pressed to go that way, neither the lesser; what holds for both goes under them.
 * Opened from an invitation, joining comes first and says whose it is; staying here still stands beside it.
 */
export function DoorTiles({
  onLocal,
  onSignIn,
  invited = false,
}: {
  onLocal: () => void
  onSignIn: () => void
  /** Opened from an invitation to a team. */
  invited?: boolean
}) {
  const local = (
    <button key="local" type="button" className={s.tile} onClick={onLocal}>
      <span className={s.tileIcon} aria-hidden="true">
        <Icon name="computer" size={18} />
      </span>
      <span className={s.tileName}>{words.local}</span>
      <span className={s.tileNote}>
        {invited
          ? `Without ${INVITE.team}’s projects. The invitation works until ${INVITE.until}.`
          : 'Free, with no account. You can sign in later, in Settings.'}
      </span>
    </button>
  )
  const signIn = (
    <button key="signIn" type="button" className={s.tile} onClick={onSignIn}>
      <span className={s.tileIcon} aria-hidden="true">
        <HalftoneMark size={20} rise={false} />
      </span>
      <span className={s.tileName}>{invited ? `Sign in and join ${INVITE.team}` : words.signIn}</span>
      <span className={s.tileNote}>
        {invited
          ? `Or make your account, as ${INVITE.email}.`
          : 'Or make an account. Reach this computer from anywhere, free, and be first to get what’s next.'}
      </span>
    </button>
  )
  return (
    <div className={s.door2}>
      <div className={`${s.tiles} ${s.tilesStacked}`}>{invited ? [signIn, local] : [local, signIn]}</div>
      <p className={s.tilesUnder}>{words.stays}</p>
    </div>
  )
}
