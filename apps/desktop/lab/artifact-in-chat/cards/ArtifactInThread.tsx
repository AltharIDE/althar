import { useEffect } from 'react'

import { Button, Icon, LiveDot, useThreadShell } from '../../../../../packages/ui/src/index.ts'
import { CANVAS, nowOf, TITLE, WAYS } from '../data'
import { Drawing } from '../looks/Drawing'
import { Frame, Strip } from '../looks/Frames'
import { lab, type LabState, moving, useLab } from '../state'
import s from './cards.module.css'

/*
 * An artifact in the thread that started it (the coordinator's, or a
 * lead's), as B has it: the artifact itself, large, as a picture in the
 * thread, its directions a strip a scroll wide, with a caption that says what
 * it is and where it stands, and Beside and Open. Each new version arrives
 * where it started as a picture of its own, the earlier folding to a line.
 * Pressed, a direction opens beside the conversation at that direction,
 * where a field on the canvas talks to its chat. Its first minutes, before
 * anything is published, show the room's own print, small.
 */

/** The artifact's item: `version` is the one the item was posted for. */
export function ArtifactInThread({ version }: { version: number }) {
  const st = useLab()
  const now = nowOf(st)
  const shell = useThreadShell()
  const open = () => lab.set({ where: 'room' })
  const beside = (page: number | null) => {
    shell.openCanvas?.({ canvasId: CANVAS, name: 'store-screenshots', title: TITLE, kind: 'boards', version: null })
    lab.set({ beside: page })
  }
  // Talking to it: it opens beside the conversation, at its pick, where a field on it goes to its chat.
  const talk = st.m === 3
  useEffect(() => {
    if (talk && version === now.version && shell.openedCanvas !== CANVAS) beside(1)
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [talk])
  // A version a later one has replaced: a line, pointing on.
  if (version !== 0 && version < now.version)
    return (
      <div className={s.superseded}>
        <span className={s.supersededThumb}>
          <Frame way="a" index={0} written={false} width={14} />
          <Frame way="b" index={0} written={false} width={14} />
        </span>
        <span className={s.supersededWords}>
          <span className={s.supersededTitle}>{TITLE}</span> v{version}
        </span>
        <span className={s.supersededOn}>v{now.version} below</span>
      </div>
    )
  const first = now.version === 0
  return (
    <figure className={s.picture} data-item-artifact>
      {version > 1 && (
        <span className={s.arrived}>
          <Icon name="boards" size={12} />
          Its chat drew v{version}
        </span>
      )}
      {first ? (
        <div className={s.pictureDrawing}>
          <Drawing key={`${st.print}${st.dark}`} print={st.print} scale="card" still={!moving(st)} />
        </div>
      ) : (
        <div className={s.film}>
          {WAYS.map((way, i) => (
            <button
              key={way.key}
              type="button"
              className={s.filmPage}
              aria-label={`Open ${way.name} beside the conversation`}
              onClick={() => beside(i)}
            >
              <Strip way={way.key} written={now.written} width={64} gap={6} />
              <span className={s.wayName}>
                <span className={s.wayKey}>{way.key.toUpperCase()}</span>
                <span className={s.wayWords}>{way.name}</span>
                {now.pick === way.key && <span className={s.pickWords}>its pick</span>}
              </span>
            </button>
          ))}
        </div>
      )}
      <figcaption className={s.caption}>
        <Icon name="boards" size={13} />
        <span className={s.captionTitle} title={TITLE}>
          {TITLE}
        </span>
        <Standing st={st} />
        <span className={s.captionActions}>
          {!first && (
            <Button size="small" variant="quiet" icon="beside" onClick={() => beside(null)}>
              Beside
            </Button>
          )}
          <Button size="small" variant="quiet" onClick={open}>
            Open
          </Button>
        </span>
      </figcaption>
      {first ? (
        <p className={s.pictureNote}>
          <span className={s.doing} data-moving={moving(st) || undefined}>
            {now.now}
          </span>
        </p>
      ) : (
        now.note !== null && <p className={s.pictureNote}>{now.note}</p>
      )}
    </figure>
  )
}

/** Where it stands, after its title: drawing, and how long; or its version and when. */
function Standing({ st }: { st: LabState }) {
  const now = nowOf(st)
  if (now.version === 0 || now.drawing)
    return (
      <span className={s.live}>
        <LiveDot />
        {now.version === 0 ? 'Drawing' : `Drawing v${now.version + 1}`}
      </span>
    )
  return (
    <span className={s.version}>
      v{now.version} · {now.when}
    </span>
  )
}
