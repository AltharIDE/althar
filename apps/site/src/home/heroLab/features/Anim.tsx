import { useLayoutEffect, useRef } from 'react'

import k from './Anim.module.css'
import { ANIMS, type AnimId } from './anims'

/*
 * PROTOTYPE (heroLab): one of the drawn features in its frame: the paper, a
 * hairline, rounded. Below the width the drawings are made for, the frame
 * draws them at that width and zooms the whole down, so their words shrink
 * with them rather than running into each other.
 */

const MADE = 420

export function Anim({ id, className }: { id: AnimId; className?: string }) {
  const frame = useRef<HTMLDivElement>(null)

  useLayoutEffect(() => {
    const el = frame.current
    if (!el) return
    const fit = () => el.style.setProperty('--z', String(Math.min(1, el.clientWidth / MADE)))
    fit()
    const watch = new ResizeObserver(fit)
    watch.observe(el)
    return () => watch.disconnect()
  }, [])

  return (
    <div ref={frame} className={className ? `${k.frame} ${className}` : k.frame} aria-hidden="true">
      <div className={k.fit}>{ANIMS[id].draw()}</div>
    </div>
  )
}
