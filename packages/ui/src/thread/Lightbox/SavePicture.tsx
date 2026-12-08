import { useEffect, useRef, useState } from 'react'

import type { IconName } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { type ImageRef, type PictureSaved, useThreadShell } from '../Shell/Shell'
import s from './SavePicture.module.css'

export interface SavePictureText {
  label: string
  /** While the person picks where it goes, and it is written there. */
  busy: string
  saved: string
  /** It wasn't kept: why, and that pressing again tries again. */
  failed: (why: string) => string
}

export const savePictureText: SavePictureText = {
  label: 'Download',
  busy: 'Downloading…',
  saved: 'Downloaded',
  failed: (why) => `${why} Press to try again.`,
}

/** A picture there is an original of to save: one with its address, neither still coming nor lost. */
export const savable = (image: ImageRef): boolean => image.src !== undefined && image.status === undefined

/** How long Downloaded shows on the button before it is Download again. */
const SAID = 2000

type Saving = { readonly kind: 'idle' | 'busy' | 'saved' } | { readonly kind: 'failed'; readonly why: string }

/**
 * Saving one picture, as its button shows it: busy from the press (the save dialog opens with it), Downloaded for a
 * moment once it is kept, back at rest where the person cancelled, and why where it wasn't kept, until it is pressed
 * again. A press while one is under way does nothing.
 */
export const useSaving = (save: ((image: ImageRef) => Promise<PictureSaved>) | undefined) => {
  const [saving, setSaving] = useState<Saving>({ kind: 'idle' })
  const live = useRef(true)
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
      clearTimeout(timer.current)
    }
  }, [])
  const start = (image: ImageRef) => {
    if (save === undefined || saving.kind === 'busy') return
    clearTimeout(timer.current)
    setSaving({ kind: 'busy' })
    void save(image)
      .catch((): PictureSaved => ({ kind: 'failed', why: 'Couldn’t save this picture.' }))
      .then((done) => {
        if (!live.current) return
        if (done.kind === 'saved') {
          setSaving({ kind: 'saved' })
          timer.current = setTimeout(() => setSaving({ kind: 'idle' }), SAID)
        } else setSaving(done.kind === 'failed' ? done : { kind: 'idle' })
      })
  }
  return { saving, start }
}

/** The icon and the words of a save as it stands. */
export const savingLooks = (saving: Saving, t: SavePictureText): { readonly icon: IconName; readonly label: string } =>
  saving.kind === 'saved'
    ? { icon: 'check', label: t.saved }
    : saving.kind === 'failed'
      ? { icon: 'problem', label: t.failed(saving.why) }
      : { icon: 'download', label: saving.kind === 'busy' ? t.busy : t.label }

export interface SavePictureProps {
  image: ImageRef
  className?: string
  text?: Partial<SavePictureText>
}

/**
 * Download, over a picture in the thread: in its top corner, shown as the pointer comes over what holds it (which is
 * `position: relative`) or as it takes focus, and always where nothing hovers. Saves the full-size original through
 * the shell's savePicture. Without that, or for a picture there is none of, nothing shows.
 */
export function SavePicture({ image, className, text }: SavePictureProps) {
  const t = { ...savePictureText, ...text }
  const { savePicture } = useThreadShell()
  const { saving, start } = useSaving(savePicture)
  if (savePicture === undefined || !savable(image)) return null
  const { icon, label } = savingLooks(saving, t)
  return (
    <IconButton
      icon={icon}
      label={label}
      size="small"
      tone={saving.kind === 'failed' ? 'danger' : 'default'}
      busy={saving.kind === 'busy'}
      tooltipAlign="end"
      className={cx(s.save, className)}
      data-state={saving.kind === 'idle' ? undefined : saving.kind}
      onClick={() => start(image)}
    />
  )
}
