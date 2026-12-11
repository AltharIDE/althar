import cat from './art/cat.webp'
import earth from './art/earth.webp'
import fuji from './art/fuji.webp'
import vase from './art/vase.webp'
import wave from './art/wave.webp'
import wavePersimmon from './art/wavePersimmon.webp'
import { Board, type BoardProps } from './Board'
import p from './Piece.module.css'

/*
 * PROTOTYPE (heroLab): the work on the design section's wall (Wall.tsx), as
 * people who make things would have it on a canvas: a poster, a record's
 * sleeve, a book's cover, a shop's page, each drawn over a public-domain
 * picture (the Met's Open Access and NASA's images, cropped and coloured
 * here: Hokusai's wave, the Earth over the Moon from Orion, Hokusai's red
 * Fuji, Hiroshige's cat at the window, a Safavid tulip vase); a bakery's
 * mark, drawn here; an app's first screen, drawn here. Pointed at, the
 * poster shows its other way, in persimmon, the record its side B and the
 * mark its colours turned round.
 */

export type PieceKind = 'poster' | 'record' | 'book' | 'shop' | 'mark' | 'app'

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
    case 'book':
      return (
        <Board {...board}>
          <div className={p.book}>
            <img src={cat} alt="" loading="lazy" />
            <div className={p.plate}>
              <b>The Cat at the Window</b>
              <span>Mei Arata</span>
            </div>
          </div>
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
        <Board {...board}>
          <App />
        </Board>
      )
    case 'shop':
      return (
        <Board {...board}>
          <div className={p.shop}>
            <img src={vase} alt="" loading="lazy" />
            <div className={p.buy}>
              <span>
                <b>Tulip vase</b>
                <i>Blue and white</i>
              </span>
              <em>€240</em>
            </div>
          </div>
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

/** An app's first screen, a wellness app's on the web: good morning, a dawn to start the day with, what there is to do. */
function App() {
  return (
    <div className={p.app}>
      <div className={p.appBar}>
        <i className={p.appLogo} />
        <span data-on="">Today</span>
        <span>Library</span>
        <span>Sleep</span>
        <i className={p.avatar} />
      </div>
      <div className={p.dawn}>
        <i className={p.sun} />
        <i className={p.hills} />
        <b>Good morning, Mara</b>
        <span>Four minutes to begin the day</span>
        <em>Begin</em>
      </div>
      <div className={p.cards}>
        {[
          ['Breathe', '4 min'],
          ['Walk', '12 min'],
          ['Sleep', '20 min'],
        ].map(([name, long]) => (
          <span key={name}>
            <i />
            <b>{name}</b>
            <small>{long}</small>
          </span>
        ))}
      </div>
    </div>
  )
}
