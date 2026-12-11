import { Icon } from '@althar/ui/foundations'
import { useEffect, useRef, useState } from 'react'

import { cx } from '../../../lib/cx'
import { CanvasScreen } from '../../bodies/desktop/CanvasScreen'
import { SCREENS } from '../../bodies/desktop/screens/list'
import { KM } from '../../story/Altitude'
import canvasStill from '../../story/canvas-signin.webp'
import st from '../../story/Story.module.css'
import x from './Gallery.module.css'

/*
 * PROTOTYPE (heroLab): the app's real screens, as the story's gallery shows
 * them (story/Story.tsx Screens), with nothing tied to the page's scroll: one
 * row running off the right edge, moved as any row is (a swipe, a trackpad,
 * the arrows by the heading), each screen snapping into place. Any of them
 * opens larger, the whole window, over the page: the arrows (or the keys)
 * go from one to the next there, and Esc, the cross or a click beside it
 * closes it. Pointed at, its picture is fetched already, so it opens at once.
 */

const FILES = import.meta.glob<string>('../../bodies/desktop/screens/*-920h.webp', { eager: true, query: '?url', import: 'default' })
const screen = (file: string) => FILES[`../../bodies/desktop/screens/${file}-920h.webp`] ?? ''
const WHOLE = import.meta.glob<string>('../../bodies/desktop/screens/*-whole-*x.webp', { eager: true, query: '?url', import: 'default' })
const whole = (file: string, x: 1 | 2) => WHOLE[`../../bodies/desktop/screens/${file}-whole-${x}x.webp`] ?? ''
/** The whole window's picture at the screen's density, fetched as it's pointed at, so it opens at once. */
const fetchWhole = (file: string) => {
  new Image().src = whole(file, window.devicePixelRatio > 1.4 ? 2 : 1)
}

export function Gallery() {
  const row = useRef<HTMLUListElement>(null)
  const box = useRef<HTMLDialogElement>(null)
  const [open, setOpen] = useState<number | null>(null)
  const shown = open === null ? null : SCREENS[open]
  const step = (way: 1 | -1) => setOpen((at) => (at === null ? at : (at + way + SCREENS.length) % SCREENS.length))
  const close = () => box.current?.close()

  // Opened, it stands over the page as a dialog of its own; the arrow keys go from one screen to the next in it.
  useEffect(() => {
    const el = box.current
    if (!el) return
    if (open === null) {
      if (el.open) el.close()
      return
    }
    if (!el.open) el.showModal()
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft') return
      e.preventDefault()
      step(e.key === 'ArrowRight' ? 1 : -1)
    }
    el.addEventListener('keydown', onKey)
    return () => el.removeEventListener('keydown', onKey)
  }, [open])

  const by = (way: 1 | -1) => {
    const el = row.current
    const card = el?.querySelector('li')
    if (!el || !card) return
    el.scrollBy({
      left: way * (card.getBoundingClientRect().width + 24),
      behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth',
    })
  }
  return (
    <section id="gallery" className={cx(st.scene, x.gallery)} aria-labelledby="gallery-h" data-km={KM.gallery}>
      <div className={cx(st.wrap, x.top)}>
        <div className={x.head}>
          <h2 id="gallery-h" className={st.title}>
            Take a peek <b>inside.</b>
          </h2>
          <p className={st.lead}>Real screens from the app, on its demo projects.</p>
        </div>
        <div className={x.arrows}>
          <button type="button" className={x.arrow} aria-label="Back" onClick={() => by(-1)}>
            <Icon name="chevronL" size={16} />
          </button>
          <button type="button" className={x.arrow} aria-label="Next" onClick={() => by(1)}>
            <Icon name="chevron" size={16} />
          </button>
        </div>
      </div>
      <ul ref={row} className={x.row}>
        {SCREENS.map((s, i) => (
          <li key={s.file}>
            <figure className={x.shot}>
              <div className={cx(st.frame, x.frame)}>
                <button
                  type="button"
                  className={x.open}
                  aria-label={`Open ${s.name} larger`}
                  onPointerEnter={() => fetchWhole(s.file)}
                  onFocus={() => fetchWhole(s.file)}
                  onClick={() => setOpen(i)}
                >
                  <span className={x.expand}>
                    <Icon name="expand" size={15} />
                  </span>
                </button>
                {s.file === 'canvas' ? (
                  <>
                    <div className={x.live}>
                      <CanvasScreen label={s.alt} />
                    </div>
                    <img className={x.still} src={canvasStill} alt={s.alt} loading="lazy" />
                  </>
                ) : (
                  <img src={screen(s.file)} alt={s.alt} loading="lazy" />
                )}
              </div>
              <figcaption>
                <b>{s.name}</b>
                <span>{s.line}</span>
              </figcaption>
            </figure>
          </li>
        ))}
      </ul>
      <dialog ref={box} className={x.box} aria-label={shown?.name} onClose={() => setOpen(null)}>
        {/* The cross first, so it's what opening it puts the focus on. */}
        <button type="button" className={cx(x.arrow, x.shut)} aria-label="Close" onClick={close}>
          <Icon name="close" size={16} />
        </button>
        <button type="button" className={cx(x.arrow, x.prev)} aria-label="Previous screen" onClick={() => step(-1)}>
          <Icon name="chevronL" size={16} />
        </button>
        <button type="button" className={cx(x.arrow, x.next)} aria-label="Next screen" onClick={() => step(1)}>
          <Icon name="chevron" size={16} />
        </button>
        {shown && (
          <figure className={x.big}>
            {/* On a phone, taller than the window is wide: panned across. */}
            <div key={shown.file} className={x.pan}>
              <img src={whole(shown.file, 1)} srcSet={`${whole(shown.file, 1)} 1x, ${whole(shown.file, 2)} 2x`} alt={shown.alt} />
            </div>
            <figcaption>
              <b>{shown.name}</b>
              <span>{shown.line}</span>
              <span className={x.count}>
                {open! + 1} / {SCREENS.length}
              </span>
            </figcaption>
          </figure>
        )}
        {/* Beside the picture, a click closes it. */}
        <button type="button" className={x.scrim} tabIndex={-1} aria-label="Close" onClick={close} />
      </dialog>
    </section>
  )
}
