import earth from './art/earth.webp'
import fuji from './art/fuji.webp'
import wave from './art/wave.webp'
import wavePersimmon from './art/wavePersimmon.webp'
import { AppScreen } from './AppScreen'
import { Board, type BoardProps } from './Board'
import p from './Piece.module.css'

/*
 * PROTOTYPE (heroLab): the work on the design section's wall (Wall.tsx), as
 * people who make things would have it on a canvas: a poster and a
 * record's sleeve, each drawn over a public-domain picture (the Met's Open
 * Access and NASA's images, cropped and coloured here: Hokusai's wave, the
 * Earth over the Moon from Orion, Hokusai's red Fuji); a bakery's
 * mark, drawn here; a music app's window open at the record's album, laid
 * out whole and shown small (AppScreen). Pointed at, the poster shows its
 * other way, in persimmon, the record its side B, the mark its colours
 * turned round and the app the same, in the dark.
 */

export type PieceKind = 'poster' | 'record' | 'mark' | 'app'

export function Piece({ kind, ...board }: { kind: PieceKind } & Omit<BoardProps, 'children' | 'then'>) {
  switch (kind) {
    case 'poster':
      return (
        <Board {...board} then={<Poster tone="persimmon" />}>
          <Poster tone="sea" />
        </Board>
      )
    case 'record':
      return (
        <Board {...board} then={<Record side="b" />}>
          <Record side="a" />
        </Board>
      )
    case 'mark':
      return (
        <Board {...board} then={<Mark tone="night" />}>
          <Mark tone="day" />
        </Board>
      )
    case 'app':
      return (
        <Board {...board} then={<AppScreen tone="dark" />}>
          <AppScreen tone="light" />
        </Board>
      )
  }
}

function Poster({ tone }: { tone: 'sea' | 'persimmon' }) {
  return (
    <div className={p.poster} data-tone={tone}>
      <img src={tone === 'sea' ? wave : wavePersimmon} alt="" loading="lazy" />
      <div className={p.band}>
        <b>Surf Club</b>
        <span>Kanagawa · Summer ’27</span>
      </div>
    </div>
  )
}

function Record({ side }: { side: 'a' | 'b' }) {
  return (
    <div className={p.record} data-side={side}>
      <img src={side === 'a' ? earth : fuji} alt="" loading="lazy" />
      <div className={p.sleeve}>
        <span>Low Orbit</span>
        <b>{side === 'a' ? 'Earthset' : 'Red Mountain'}</b>
      </div>
      {side === 'b' && <i className={p.side}>Side B</i>}
    </div>
  )
}

/** A bakery's mark: a loaf, scored three times, over its name; or, its other way, the colours turned round. */
function Mark({ tone }: { tone: 'day' | 'night' }) {
  return (
    <div className={p.mark} data-tone={tone}>
      <svg viewBox="0 0 100 64" aria-hidden="true">
        <path className={p.loaf} d="M10 56c0-26 17-44 40-44s40 18 40 44c0 3-2 5-5 5H15c-3 0-5-2-5-5Z" />
        <path className={p.score} d="M33 26l8 14M47 22l8 14M61 26l8 14" />
      </svg>
      <b>crumb</b>
    </div>
  )
}
