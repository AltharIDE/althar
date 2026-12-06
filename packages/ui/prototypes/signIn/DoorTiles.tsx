import { HalftoneMark } from '../../src/foundations/HalftoneMark/HalftoneMark'
import { Icon } from '../../src/foundations/Icon/Icon'
import s from './lab.module.css'
import { words } from './signIn'

/** A door of two: each a whole tile, pressed to go that way. Neither is the lesser; what doesn't change goes under both. */
export function DoorTiles({ onLocal, onSignIn }: { onLocal: () => void; onSignIn: () => void }) {
  return (
    <div className={s.door2}>
      <div className={s.tiles}>
        <button type="button" className={s.tile} onClick={onLocal}>
          <span className={s.tileIcon} aria-hidden="true">
            <Icon name="computer" size={18} />
          </span>
          <span className={s.tileName}>{words.local}</span>
          <span className={s.tileNote}>No account needed. You can sign in later, in Settings.</span>
        </button>
        <button type="button" className={s.tile} onClick={onSignIn}>
          <span className={s.tileIcon} aria-hidden="true">
            <HalftoneMark size={20} rise={false} />
          </span>
          <span className={s.tileName}>{words.signIn}</span>
          <span className={s.tileNote}>Or make an account. {words.why}</span>
        </button>
      </div>
      <p className={s.tilesUnder}>Your projects stay on this computer either way.</p>
    </div>
  )
}
