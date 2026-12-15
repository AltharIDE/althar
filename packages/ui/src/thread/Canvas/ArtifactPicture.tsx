import { Icon } from '../../foundations/Icon/Icon'
import type { IconName } from '../../foundations/Icon/icons'
import { cx } from '../../lib/dom/cx'
import { Button } from '../../primitives/Button/Button'
import { LiveDot } from '../../primitives/LiveDot/LiveDot'
import { ArtifactDrawing } from './ArtifactDrawing'
import type { CanvasKind } from './canvas'
import s from './ArtifactPicture.module.css'

/*
 * An artifact in the thread that started it (ADR-104): the artifact itself,
 * as large as the conversation, as a picture, with a caption that says what
 * it is and where it stands, and the ways to it: Beside opens it beside the
 * conversation, Open takes the person to it in its room, where they talk to
 * it. While its chat draws the first version, the picture is the room's own
 * drawing, small. A later version arrives where it started as a picture of
 * its own, saying so; the earlier fold to a line that points on.
 */

export const artifactPictureText = {
  open: 'Open',
  beside: 'Beside',
  openNamed: (title: string) => `Open ${title}`,
  drawing: 'Drawing',
  asks: 'Asks you',
  notDrawn: 'Not drawn yet',
  drawingNext: (version: number) => `Drawing v${version}`,
  version: (version: number, when: string | undefined) => (when === undefined ? `v${version}` : `v${version} · ${when}`),
  arrived: (version: number) => `Its chat drew v${version}`,
  below: (version: number) => `v${version} below`,
}

/** Each kind's glyph, where there is no picture of it to show. */
const GLYPHS: Readonly<Record<CanvasKind, IconName>> = {
  markdown: 'file',
  mermaid: 'canvas',
  svg: 'canvas',
  picture: 'image',
  file: 'file',
  html: 'globe',
  boards: 'boards',
}

export interface ArtifactPictureProps {
  title: string
  /** Its latest version; null while its chat draws the first. */
  version: number | null
  /** Its chat is at work: on the first version, or on the next. */
  drawing: boolean
  /** Its chat asks the person something before anything is drawn. */
  asks?: boolean
  /** When its latest version came: 2m ago. */
  when?: string
  /** A picture of its latest version as drawn; without one, its kind's glyph. */
  picture?: string | null
  kind?: CanvasKind
  /** What its latest version changed, in its chat's line. */
  note?: string | null
  /** This picture is of a version that came later than the artifact started: it says so over it. */
  arrived?: number
  /** A later version has come since, below: this one folds to a line. */
  folded?: { readonly latest: number }
  /** Opens it beside the conversation; absent while there is nothing drawn to open there. */
  onBeside?: () => void
  /** Takes the person to it, in its room. */
  onOpen: () => void
  className?: string
  text?: Partial<typeof artifactPictureText>
}

export function ArtifactPicture({
  title,
  version,
  drawing,
  asks = false,
  when,
  picture = null,
  kind = 'boards',
  note,
  arrived,
  folded,
  onBeside,
  onOpen,
  className,
  text,
}: ArtifactPictureProps) {
  const t = { ...artifactPictureText, ...text }
  if (folded !== undefined && version !== null)
    return (
      <div className={cx(s.folded, className)}>
        <span className={s.foldedTile} aria-hidden="true">
          <Icon name="boards" size={12} />
        </span>
        <button type="button" className={s.foldedName} onClick={onBeside ?? onOpen}>
          <span className={s.foldedTitle}>{title}</span> v{version}
        </button>
        <span className={s.foldedOn}>{t.below(folded.latest)}</span>
      </div>
    )
  const first = version === null
  return (
    <figure className={cx(s.picture, className)}>
      {arrived !== undefined && (
        <span className={s.arrived}>
          <Icon name="boards" size={12} />
          {t.arrived(arrived)}
        </span>
      )}
      <button
        type="button"
        className={s.well}
        data-first={first || undefined}
        data-empty={(!first && picture === null) || undefined}
        aria-label={t.openNamed(title)}
        onClick={onBeside ?? onOpen}
      >
        {first ? (
          // Moving only while its chat works: stopped, or asking, it stands still.
          <ArtifactDrawing scale="card" still={!drawing} />
        ) : picture !== null ? (
          <img className={s.image} src={picture} alt="" draggable={false} />
        ) : (
          <span className={s.glyph}>
            <Icon name={GLYPHS[kind]} size={28} />
          </span>
        )}
      </button>
      <figcaption className={s.caption}>
        <Icon name="boards" size={13} />
        <span className={s.title} title={title}>
          {title}
        </span>
        {drawing ? (
          <span className={s.live}>
            <LiveDot />
            {first ? t.drawing : t.drawingNext(version + 1)}
          </span>
        ) : first ? (
          <span className={asks ? s.asks : s.version}>{asks ? t.asks : t.notDrawn}</span>
        ) : (
          <span className={s.version}>{t.version(version, when)}</span>
        )}
        <span className={s.actions}>
          {onBeside !== undefined && !first && (
            <Button size="small" variant="quiet" icon="beside" onClick={onBeside}>
              {t.beside}
            </Button>
          )}
          <Button size="small" variant="quiet" onClick={onOpen}>
            {t.open}
          </Button>
        </span>
      </figcaption>
      {note !== undefined && note !== null && note !== '' && !first && <p className={s.note}>{note}</p>}
    </figure>
  )
}
