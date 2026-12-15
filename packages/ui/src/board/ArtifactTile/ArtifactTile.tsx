import { words } from '@althar/words'

import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { LiveDot } from '../../primitives/LiveDot/LiveDot'
import { CardTitle } from '../Board/CardTitle'
import b from '../Board/Board.module.css'
import s from './ArtifactTile.module.css'

/*
 * An artifact's own chat on the board (ADR-104), once there is something of
 * it to show: a tile that is mostly the artifact itself, its latest version
 * as a picture, where it stands on a chip, its title on a band across its
 * foot. In Needs you while its chat asks the person something, what it asks
 * under it, with its choices, answered on the tile; in Running while its chat
 * works on the next version. Nothing on it moves: the board is glanced at,
 * not watched. Pressed, it opens the artifact. Before anything is drawn the
 * board's own card stands for it, said to be an artifact.
 */

export const artifactTileText = words.kit.board.artifactTile

export interface ArtifactTileQuestion {
  readonly text: string
  readonly options: ReadonlyArray<{ readonly value: string; readonly label: string }>
  /** Answers it with the choice pressed: the tile moves on at once, its chat on the answer. */
  readonly onAnswer: (value: string) => void
}

export type ArtifactTileProps = RootProps<
  'article',
  {
    title: string
    /** Waiting on the person, in violet; or its chat at work. */
    asks: boolean
    /** Where it stands, on its chip: Asks you, Drawing v3. */
    word: string
    /** A picture of its latest version as drawn; without one, the artifact's glyph. */
    picture: string | null
    /** What its chat asks, with its choices, where it asks one with choices; else what it asks, in words. */
    question?: ArtifactTileQuestion | string
    /** What its chat is at, while it works. */
    doing?: string
    /** Open beside the board. */
    current?: boolean
    onOpen?: () => void
    text?: Partial<typeof artifactTileText>
  }
>

export function ArtifactTile({
  title,
  asks,
  word,
  picture,
  question,
  doing,
  current,
  onOpen,
  text,
  className,
  ...rest
}: ArtifactTileProps) {
  const t = { ...artifactTileText, ...text }
  return (
    <article className={cx(b.card, s.tile, className)} data-asks={asks || undefined} aria-current={current || undefined} {...rest}>
      <div className={s.art}>
        <span className={s.picture}>
          {picture !== null ? (
            <img className={s.image} src={picture} alt="" draggable={false} />
          ) : (
            <span className={s.glyph} aria-hidden="true">
              <Icon name="boards" size={24} />
            </span>
          )}
        </span>
        <span className={s.chip} data-asks={asks || undefined}>
          {asks ? <Icon name="boards" size={11} /> : <LiveDot />}
          {word}
        </span>
        <CardTitle className={s.title} {...(onOpen === undefined ? {} : { onOpen })}>
          {title}
        </CardTitle>
      </div>
      {question !== undefined && (
        <div className={s.ask}>
          <p className={s.question}>{typeof question === 'string' ? question : question.text}</p>
          {typeof question !== 'string' && question.options.length > 0 && (
            <fieldset className={s.choices} aria-label={question.text}>
              {question.options.map((one) => (
                <button
                  key={one.value}
                  type="button"
                  className={s.choice}
                  aria-label={t.answer(one.label)}
                  onClick={(event) => {
                    event.stopPropagation()
                    question.onAnswer(one.value)
                  }}
                >
                  {one.label}
                </button>
              ))}
            </fieldset>
          )}
        </div>
      )}
      {question === undefined && doing !== undefined && doing !== '' && <p className={s.doing}>{doing}</p>}
    </article>
  )
}
