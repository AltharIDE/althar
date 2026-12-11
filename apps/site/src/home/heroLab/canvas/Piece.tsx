import apples from './art/apples.webp'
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
 * sleeve, a book's cover, a bottle's label, a shop's page. Each is drawn
 * over a public-domain picture (the Met's Open Access and NASA's images,
 * cropped and coloured here): Hokusai's wave, the Earth over the Moon from
 * Orion, Hokusai's red Fuji, Hiroshige's cat at the window, Cézanne's apples
 * and a Safavid tulip vase. Pointed at, the poster shows its other way, in
 * persimmon, and the record its side B.
 */

export type PieceKind = 'poster' | 'record' | 'book' | 'label' | 'shop'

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
    case 'label':
      return (
        <Board {...board}>
          <div className={p.label}>
            <img src={apples} alt="" loading="lazy" />
            <div className={p.tag}>
              <span>Orchard Nº 4</span>
              <b>Dry Cider</b>
              <i>5.2% · 750 ml</i>
            </div>
          </div>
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
