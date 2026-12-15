import type { ReactNode } from 'react'

import { Bar } from '../FileViewer/Bar'
import s from './Media.module.css'

/** A film or a sound, read as it plays: it starts only when the person plays it. */
export function PlayerView({
  kind,
  url,
  name,
  onFailed,
  before,
}: {
  kind: 'video' | 'audio'
  url: string
  name: string
  onFailed: () => void
  before?: ReactNode
}) {
  return (
    <>
      {before !== undefined && <Bar start={before} />}
      <div className={s.room} data-kind={kind}>
        {kind === 'video' ? (
          // oxlint-disable-next-line jsx-a11y/media-has-caption -- the file is the person's own: its captions, where it has any, are in it
          <video className={s.video} src={url} aria-label={name} controls preload="metadata" playsInline onError={onFailed} />
        ) : (
          // oxlint-disable-next-line jsx-a11y/media-has-caption -- the file is the person's own, and says nothing of its words
          <audio className={s.audio} src={url} aria-label={name} controls preload="metadata" onError={onFailed} />
        )}
      </div>
    </>
  )
}
