import { Dialog } from 'radix-ui'
import { useCallback, useEffect, useState, type CSSProperties, type KeyboardEvent } from 'react'

import { type Words, words } from '@althar/words'

import { cx } from '../../lib/dom/cx'
import { useControlled } from '../../lib/dom/controlled'
import { useModalExit } from '../../lib/motion/leaveBehind'
import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import type { ImageRef, PictureSaved } from '../Shell/Shell'
import s from './Lightbox.module.css'
import { recordingPoster } from './poster'
import { savable, type SavePictureText, savePictureText, savingLooks, useSaving } from './SavePicture'

export type ImageViewText = Words['kit']['thread']['imageView']

export const imageViewText: ImageViewText = words.kit.thread.imageView

export interface ImageViewProps {
  image: ImageRef
  className?: string
  fit?: 'contain' | 'cover'
  /** `thumb` draws the smaller copy where there is one, as Shots does. */
  size?: 'full' | 'thumb'
  /** Animated images are still until their lightbox explicitly plays them. */
  animate?: boolean
  text?: Partial<ImageViewText>
  /** Told the picture's own size once it has loaded, for where the box wasn't given one. */
  onSize?: (width: number, height: number) => void
}

/**
 * An image as a reference draws it: the picture at its src, with its words
 * as alt text, or the stand-in it carries. The browser decodes it off the
 * main thread, and only once it nears the screen; its box keeps its shape
 * until then, so nothing below it moves when it arrives.
 */
export function ImageView({ image, className, fit = 'contain', size = 'full', animate = false, text, onSize }: ImageViewProps) {
  const src = size === 'thumb' ? (image.thumb ?? image.src) : image.src
  /* keyed by the picture, so another one starts loading afresh */
  if (image.status === 'loading') return <span className={cx(s.waiting, className)} data-state="loading" aria-hidden="true" />
  if (src && image.status !== 'failed' && image.animated && !animate && image.poster === undefined)
    return <StillPicture key={src} src={src} image={image} fit={fit} className={className} text={text} onSize={onSize} />
  if (src && image.status !== 'failed')
    return (
      <Picture
        key={src}
        src={image.animated && !animate ? (image.poster ?? src) : src}
        image={image}
        fit={fit}
        className={className}
        text={text}
        onSize={onSize}
      />
    )
  if (image.view && image.status !== 'failed') return <span className={className}>{image.view}</span>
  return <Unshown image={image} className={className} text={text} />
}

function StillPicture(props: Parameters<typeof Picture>[0]) {
  const { src, image, className, text } = props
  const [poster, setPoster] = useState<string | null>()
  useEffect(() => {
    let live = true
    let url: string | undefined
    void recordingPoster(src, image.width, image.height).then((blob) => {
      if (!live) return
      url = blob === null ? undefined : URL.createObjectURL(blob)
      setPoster(url ?? null)
    })
    return () => {
      live = false
      if (url !== undefined) URL.revokeObjectURL(url)
    }
  }, [src, image.width, image.height])
  if (poster === undefined) return <span className={cx(s.waiting, className)} data-state="loading" aria-hidden="true" />
  return poster === null ? <Unshown image={image} className={className} text={text} /> : <Picture key={poster} {...props} src={poster} />
}

function Picture({
  src,
  image,
  fit,
  className,
  text,
  onSize,
}: {
  src: string
  image: ImageRef
  fit: 'contain' | 'cover'
  className: string | undefined
  text: Partial<ImageViewText> | undefined
  onSize: ((width: number, height: number) => void) | undefined
}) {
  const [state, setState] = useState<'loading' | 'loaded' | 'failed'>('loading')
  const loaded = (img: HTMLImageElement) => {
    setState('loaded')
    if (img.naturalWidth > 0) onSize?.(img.naturalWidth, img.naturalHeight)
  }
  /* a picture the browser already has may be complete before React hears its load */
  const seen = useCallback(
    (img: HTMLImageElement | null) => {
      if (img?.complete === true && img.naturalWidth > 0) loaded(img)
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  )
  if (state === 'failed') return <Unshown image={image} className={className} text={text} />
  return (
    <img
      ref={seen}
      className={cx(s.img, fit === 'cover' && s.cover, className)}
      src={src}
      alt={image.alt ?? image.name}
      width={image.width}
      height={image.height}
      loading="lazy"
      decoding="async"
      data-state={state}
      onLoad={(e) => loaded(e.currentTarget)}
      onError={() => setState('failed')}
    />
  )
}

function Unshown({ image, className, text }: { image: ImageRef; className: string | undefined; text: Partial<ImageViewText> | undefined }) {
  const t = { ...imageViewText, ...text }
  const failed = image.status === 'failed' || image.src !== undefined
  return (
    <span className={cx(s.none, className)} data-state={failed ? 'failed' : undefined}>
      <span>{image.alt ?? image.name}</span>
      {failed && <span className={s.why}>{t.failed}</span>}
    </span>
  )
}

export type LightboxText = Words['kit']['thread']['lightbox'] & { image: Partial<ImageViewText>; save: Partial<SavePictureText> }

export const lightboxText: LightboxText = { ...words.kit.thread.lightbox, image: {}, save: {} }

export interface LightboxProps {
  /** The images it can show: one, or the set it was opened from, such as a turn's screenshots. */
  images: readonly ImageRef[]
  /** Which one shows. With `onIndexChange`, the parent drives it. */
  index?: number
  /** Which one shows first, when the Lightbox keeps it. */
  defaultIndex?: number
  onIndexChange?: (index: number) => void
  onClose: () => void
  /** Open the image in the system's viewer. Without it, there is no such button. */
  onOpen?: (image: ImageRef) => void
  /** Saves the one showing, its full-size original, where the person chooses. Without it, there is no such button. */
  onSave?: (image: ImageRef) => Promise<PictureSaved>
  text?: Partial<LightboxText>
}

/**
 * Tells the figure how tall its caption is, so the picture takes the height it
 * leaves. Set on the element itself, a frame later: the picture's width follows,
 * and the caption's with it, which the observer mustn't answer within one.
 */
const roomForCaption = (caption: HTMLElement) => {
  if (typeof ResizeObserver === 'undefined') return undefined
  let frame = 0
  const watch = new ResizeObserver(() => {
    cancelAnimationFrame(frame)
    frame = requestAnimationFrame(() => caption.parentElement?.style.setProperty('--caption', `${caption.offsetHeight}px`))
  })
  watch.observe(caption)
  return () => {
    cancelAnimationFrame(frame)
    watch.disconnect()
  }
}

/* a focused drawing longer than its frame has the keys that scroll it that way; anywhere else they move between the pictures */
const scrollsBy = ({ key, target }: KeyboardEvent) => {
  if (!(target instanceof HTMLElement) || target.dataset.drawing === undefined) return false
  if (key === 'ArrowLeft' || key === 'ArrowRight') return target.scrollWidth > target.clientWidth
  return (key === 'Home' || key === 'End') && target.scrollHeight > target.clientHeight
}

/**
 * Images at full size, over everything. A modal dialog: focus stays inside
 * it while it is open, Escape or a click outside closes it, and focus goes
 * back to what opened it. With a set, the arrow keys and the buttons beside
 * the name move between them, and the position is announced. A click or Z
 * shows the picture at its actual size, scrolling where it is larger than the screen. A drawing
 * (a view with a `scale`) is as large as the screen has room for, whole, and scrolls in its frame
 * where it can't be. Mount it to open it.
 */
export function Lightbox({ images, index, defaultIndex = 0, onIndexChange, onClose, onOpen, onSave, text }: LightboxProps) {
  const t = { ...lightboxText, ...text }
  const [at, setAt] = useControlled(index, defaultIndex, onIndexChange)
  /* what had focus when it opened, which gets it back when it closes */
  const [back] = useState(() => (document.activeElement instanceof HTMLElement ? document.activeElement : null))
  const count = images.length
  const shown = Math.min(Math.max(at, 0), Math.max(count - 1, 0))
  const image = images[shown]
  const several = count > 1
  /* sizes learned as pictures load, for those the reference didn't give: they serve actual size, but the frame stays as it was, so nothing moves on arrival */
  const [measured, setMeasured] = useState<{ src: string | undefined; width: number; height: number }>()
  /* the one at actual size, until another shows */
  const [actual, setActual] = useState<ImageRef>()
  // Motion is opt-in, including with reduced motion. Changing images stops playback.
  const [playing, setPlaying] = useState<ImageRef>()
  const move = (by: number) => {
    if (several) setAt((shown + by + count) % count)
  }
  const known =
    image && image.width && image.height
      ? { width: image.width, height: image.height }
      : measured?.src === image?.src
        ? measured
        : undefined
  /* actual size lasts for one showing: another image, and back, starts fitted */
  const [seen, setSeen] = useState(image)
  if (seen !== image) {
    setSeen(image)
    setActual(undefined)
    setPlaying(undefined)
  }
  /* given both ways up front, the frame takes the picture's shape; otherwise it stays, and the picture is capped at its measured size inside it */
  const upfront = Boolean(image?.width && image?.height)
  /* a drawing has no size of its own to show it at: the frame fits it to the screen (its CSS), and nothing zooms */
  const drawing = upfront && image?.src === undefined && image?.view !== undefined ? image.scale : undefined
  const zoomed = actual === image && known !== undefined && drawing === undefined
  const frame =
    known === undefined
      ? undefined
      : ({
          [upfront || zoomed ? '--w' : '--nw']: known.width,
          [upfront || zoomed ? '--h' : '--nh']: known.height,
          ...(drawing && { '--least': drawing.least, '--most': drawing.most, '--scrolling': drawing.scrolling }),
        } as CSSProperties)
  const zoom = () => {
    if (known && !drawing) setActual(zoomed ? undefined : image)
  }
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.defaultPrevented) return
    if ((e.key === 'z' || e.key === 'Z') && !e.metaKey && !e.ctrlKey && !e.altKey) {
      zoom()
      e.preventDefault()
      return
    }
    if (!several || scrollsBy(e)) return
    if (e.key === 'ArrowRight') move(1)
    else if (e.key === 'ArrowLeft') move(-1)
    else if (e.key === 'Home') setAt(0)
    else if (e.key === 'End') setAt(count - 1)
    else return
    e.preventDefault()
  }
  // As it unmounts it fades, quicker than it came.
  const { scrim, box } = useModalExit(() => [{ opacity: 1 }, { opacity: 0 }], image !== undefined)
  if (image === undefined) return null
  return (
    <Dialog.Root
      open
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay ref={scrim} className={s.overlay} data-fade="" />
        <Dialog.Content
          ref={box}
          data-fade=""
          className={cx('ch-root', s.dialog)}
          aria-describedby={undefined}
          onKeyDown={onKeyDown}
          onCloseAutoFocus={(e) => {
            /* Radix sends focus to a trigger; this opens without one, so it goes back to what had it */
            e.preventDefault()
            back?.focus()
          }}
        >
          <figure className={s.figure}>
            {/* eslint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-static-element-interactions -- Z does the same from the keyboard */}
            <div
              className={s.image}
              style={frame}
              data-sized={known && !drawing ? '' : undefined}
              data-measured={known && !upfront ? '' : undefined}
              data-actual={zoomed ? '' : undefined}
              data-drawing={drawing ? '' : undefined}
              /* one larger than the screen scrolls in its frame, from the keyboard too */
              tabIndex={drawing ? 0 : undefined}
              onClick={zoom}
            >
              <ImageView
                key={playing === image ? image.src : (image.thumb ?? image.src)}
                className={drawing ? s.drawing : undefined}
                image={image.animated && playing !== image && image.thumb ? { ...image, src: image.thumb } : image}
                animate={playing === image}
                text={t.image}
                onSize={(width, height) => setMeasured({ src: image.src, width, height })}
              />
            </div>
            <figcaption ref={roomForCaption} className={s.caption}>
              <div className={s.words}>
                {/* cut after three lines, so the whole of it is on hover */}
                <Dialog.Title className={s.name} title={image.label ?? image.name}>
                  {image.label ?? image.name}
                </Dialog.Title>
                <div className={s.facts}>
                  {image.meta && <span className={s.meta}>{image.meta}</span>}
                  {several && <span className={s.position}>{t.position(shown + 1, count)}</span>}
                </div>
              </div>
              <span className={s.actions}>
                {image.animated && (
                  <ActionButton
                    tone="onDark"
                    icon={playing === image ? 'pause' : 'play'}
                    aria-pressed={playing === image}
                    onClick={() => setPlaying(playing === image ? undefined : image)}
                  >
                    {playing === image ? t.pause : t.play}
                  </ActionButton>
                )}
                {several && (
                  <>
                    <ActionButton tone="onDark" icon="chevronL" aria-label={t.previous} onClick={() => move(-1)} />
                    <ActionButton tone="onDark" icon="chevron" aria-label={t.next} onClick={() => move(1)} />
                  </>
                )}
                {onSave && savable(image) && <SaveShown key={image.src} image={image} save={onSave} text={t.save} />}
                {onOpen && (
                  <ActionButton tone="onDark" icon="external" onClick={() => onOpen(image)}>
                    {t.open}
                  </ActionButton>
                )}
                <Dialog.Close asChild>
                  <ActionButton tone="onDark" icon="close" kbd={t.closeKey} autoFocus>
                    {t.close}
                  </ActionButton>
                </Dialog.Close>
              </span>
            </figcaption>
          </figure>
          {/* another one showing is said, by name and place */}
          {several && (
            <VisuallyHidden>
              <output>{t.moved(image.label ?? image.name, shown + 1, count)}</output>
            </VisuallyHidden>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

/** Download, beside the picture's name: the one showing, each picture's save its own, so moving on starts afresh. Where it
 * wasn't kept it says why, and a press tries again. */
function SaveShown({
  image,
  save,
  text,
}: {
  image: ImageRef
  save: (image: ImageRef) => Promise<PictureSaved>
  text: Partial<SavePictureText>
}) {
  const { saving, start } = useSaving(save)
  const { icon, label } = savingLooks(saving, { ...savePictureText, ...text })
  return (
    <ActionButton tone="onDark" icon={icon} aria-busy={saving.kind === 'busy' || undefined} onClick={() => start(image)}>
      {saving.kind === 'failed' ? saving.why : label}
    </ActionButton>
  )
}
