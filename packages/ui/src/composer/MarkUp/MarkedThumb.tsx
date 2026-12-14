import { useState } from 'react'

import { MarksOverlay } from './MarksOverlay'
import type { Mark } from './marks'
import { PIN_RADIUS } from './marks'
import s from './MarkUp.module.css'

/*
 * A small copy of an image with its marks over it, for where it waits in a
 * composer: the original, drawn small and cropped to fill its box, and the
 * marks on it drawn larger than their size to the image, so a pin is still a dot
 * at this size. The pixels aren't touched: they are drawn at the send.
 */

/** How wide a pin shows on a thumbnail, in pixels. */
const PIN_SHOWN = 5

export function MarkedThumb({
  src,
  alt,
  marks,
  box,
  size: known,
  className,
}: {
  src: string
  alt: string
  marks: ReadonlyArray<Mark>
  /** The box it is drawn in, a square this many pixels across. */
  box: number
  /** Its size in pixels, where it is known before it loads. */
  size?: { readonly width: number; readonly height: number }
  className?: string
}) {
  const [size, setSize] = useState<{ readonly width: number; readonly height: number } | null>(known ?? null)
  // The image is drawn to fill its box, so its short side is what the box's side shows.
  const unit = size === null ? 1 : (PIN_SHOWN * Math.min(size.width, size.height)) / (PIN_RADIUS * box)
  return (
    <>
      <img
        src={src}
        alt={alt}
        className={className}
        onLoad={(event) => {
          const { naturalWidth, naturalHeight } = event.currentTarget
          if (naturalWidth > 0) setSize({ width: naturalWidth, height: naturalHeight })
        }}
      />
      {size !== null && marks.length > 0 && (
        <MarksOverlay className={s.thumbMarks} marks={marks} width={size.width} height={size.height} unit={unit} />
      )}
    </>
  )
}
