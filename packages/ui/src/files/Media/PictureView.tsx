import { type ReactNode, useLayoutEffect, useRef, useState } from 'react'

import { Skeleton } from '../../primitives/Skeleton/Skeleton'
import { Bar, Zoom } from '../FileViewer/Bar'
import type { FileViewerText } from '../text'
import s from './Media.module.css'

/** A picture, whole in the room there is at first, and nearer as the person zooms. An SVG is a picture too: nothing in it runs. */
export function PictureView({
  url,
  name,
  onFailed,
  before,
  text: t,
}: {
  url: string
  name: string
  onFailed: () => void
  before?: ReactNode
  text: FileViewerText
}) {
  const box = useRef<HTMLDivElement>(null)
  const [room, setRoom] = useState({ width: 0, height: 0 })
  const [size, setSize] = useState<{ width: number; height: number } | null>(null)
  const [zoom, setZoom] = useState<number | null>(null)
  useLayoutEffect(() => {
    const el = box.current
    if (el === null) return undefined
    const measure = () => setRoom({ width: el.clientWidth, height: el.clientHeight })
    measure()
    const watch = new ResizeObserver(measure)
    watch.observe(el)
    return () => watch.disconnect()
  }, [])
  const fit = size === null || room.width === 0 ? 1 : Math.min(1, (room.width - 40) / size.width, (room.height - 40) / size.height)
  const scale = zoom ?? Math.max(0.01, fit)
  return (
    <>
      <Bar
        start={
          <>
            {before}
            {size !== null && <span className={s.size}>{`${size.width} × ${size.height}`}</span>}
          </>
        }
      >
        <Zoom scale={scale} onZoom={setZoom} onFit={() => setZoom(null)} fitted={zoom === null} text={t} />
      </Bar>
      <div ref={box} className={s.room} tabIndex={0}>
        {size === null && <Skeleton shape="block" className={s.waiting} />}
        <img
          className={s.picture}
          src={url}
          alt={name}
          decoding="async"
          data-waiting={size === null || undefined}
          style={size === null ? undefined : { width: size.width * scale, height: size.height * scale }}
          onLoad={(event) => {
            const { naturalWidth, naturalHeight } = event.currentTarget
            // A drawing that names no size of its own has the one a browser gives it.
            setSize({ width: naturalWidth || 300, height: naturalHeight || 150 })
          }}
          onError={onFailed}
        />
      </div>
    </>
  )
}
