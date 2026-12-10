import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'

import { StrictMode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'

import { DIRECTIONS, type Direction, directionOf } from './directions'
import { type Drawing, drawingOf } from './draw/catalog'
import { pictureOf } from './draw/picture'
import s from './lab.module.css'
import { lab, useLook } from './state'

/*
 * The Christmas icons lab (README.md): one direction for the set at a time, picked on the bar along the foot or by
 * its key. Its icons large, with what each is; in a Dock on a light desk and a dark one; at every size the Dock and
 * Finder draw them; and in the app's own Settings, light and dark, where the person would choose one.
 */

interface Shown {
  readonly drawing: Drawing
  readonly picture: string
}

/** The direction's icons, drawn: the shipped PNG for one kept, the drawing rasterised for one new. */
const useSet = (direction: Direction): ReadonlyArray<Shown> | null => {
  const [set, setSet] = useState<{ id: string; shown: ReadonlyArray<Shown> } | null>(null)
  useEffect(() => {
    let live = true
    void Promise.all(
      direction.icons.map(async (key) => {
        const drawing = drawingOf(key)
        return { drawing, picture: drawing.shipped ?? (await pictureOf(key, drawing.draw ?? (() => ''))) }
      }),
    ).then((shown) => live && setSet({ id: direction.id, shown }))
    return () => {
      live = false
    }
  }, [direction])
  return set?.id === direction.id ? set.shown : null
}

const SIZES = [128, 64, 48, 32, 16] as const

function Large({ set }: { set: ReadonlyArray<Shown> }) {
  return (
    <div className={s.large}>
      {set.map(({ drawing, picture }) => (
        <figure key={drawing.key} className={s.one}>
          <img src={picture} width={200} height={200} alt="" />
          <figcaption>
            <strong>{drawing.name}</strong>
            <span>{drawing.idea}</span>
          </figcaption>
        </figure>
      ))}
    </div>
  )
}

/** A Dock on a desk: a few apps drawn plain either side, as Settings' own preview draws them, and the set among them. */
function Dock({ set, tone }: { set: ReadonlyArray<Shown>; tone: 'light' | 'dark' }) {
  return (
    <div className={s.desk} data-tone={tone}>
      <div className={s.dock}>
        <span className={s.ghost} />
        <span className={s.ghost} />
        {set.map(({ drawing, picture }) => (
          <span key={drawing.key} className={s.app} title={drawing.name}>
            <img src={picture} width={64} height={64} alt="" />
          </span>
        ))}
        <span className={s.ghost} />
        <span className={s.rule} />
        <span className={s.ghost} />
      </div>
    </div>
  )
}

function Sizes({ set, tone }: { set: ReadonlyArray<Shown>; tone: 'light' | 'dark' }) {
  return (
    <div className={s.sizes} data-tone={tone}>
      {SIZES.map((size) => (
        <div key={size} className={s.size}>
          <span className={s.px}>{size}</span>
          {set.map(({ drawing, picture }) => (
            <span key={drawing.key} className={s.cell} style={{ width: Math.max(size, 64) }}>
              <img src={picture} width={size} height={size} alt="" />
            </span>
          ))}
        </div>
      ))}
    </div>
  )
}

function Frames({ direction }: { direction: Direction }) {
  return (
    <div className={s.frames}>
      {(['light', 'dark'] as const).map((theme) => (
        <figure key={theme} className={s.frame}>
          <iframe key={direction.id} title={`Settings, ${theme}`} src={`./settings.html?look=${direction.id}&theme=${theme}`} />
          <figcaption>Settings › Appearance, {theme}</figcaption>
        </figure>
      ))}
    </div>
  )
}

function Bar() {
  const look = useLook()
  useEffect(() => {
    const act = (key: string): boolean => {
      const upper = key.toUpperCase()
      const to = DIRECTIONS.find((one) => one.key === upper)
      if (to !== undefined) lab.set(to.id)
      else if (key === '[' || key === 'ArrowLeft') lab.step(-1)
      else if (key === ']' || key === 'ArrowRight') lab.step(1)
      else return false
      return true
    }
    const onKey = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey) return
      if (act(event.key)) event.preventDefault()
    }
    // Keys pressed in a frame come here too.
    const onMessage = (event: MessageEvent) => {
      const key = (event.data as { labKey?: unknown } | null)?.labKey
      if (typeof key === 'string') act(key)
    }
    window.addEventListener('keydown', onKey)
    window.addEventListener('message', onMessage)
    return () => {
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('message', onMessage)
    }
  }, [])
  return (
    <div className={s.bar} role="toolbar" aria-label="Lab">
      <span className={s.name}>Christmas icons</span>
      <fieldset className={s.choice} aria-label="Direction">
        {DIRECTIONS.map((one) => (
          <button key={one.id} type="button" title={one.idea} aria-pressed={one.id === look} onClick={() => lab.set(one.id)}>
            <kbd>{one.key}</kbd> {one.name}
          </button>
        ))}
      </fieldset>
      <span className={s.gap} />
      <button type="button" onClick={() => lab.step(-1)} aria-label="The direction before">
        <kbd>[</kbd>
      </button>
      <button type="button" onClick={() => lab.step(1)} aria-label="The direction after">
        <kbd>]</kbd>
      </button>
    </div>
  )
}

function Lab() {
  const direction = directionOf(useLook())
  const set = useSet(direction)
  useEffect(() => {
    if (set !== null) document.body.dataset.ready = ''
    else delete document.body.dataset.ready
  }, [set])
  return (
    <div className={s.lab}>
      <main className={s.page}>
        <div data-shot="icons">
          <header className={s.head}>
            <h1>
              <kbd>{direction.key}</kbd> {direction.name}
            </h1>
            <p>{direction.idea}</p>
          </header>
          {set === null ? (
            <p className={s.drawing}>Drawing…</p>
          ) : (
            <>
              <Large set={set} />
              <section className={s.section}>
                <h2>In the Dock</h2>
                <div className={s.pair}>
                  <Dock set={set} tone="light" />
                  <Dock set={set} tone="dark" />
                </div>
              </section>
              <section className={s.section}>
                <h2>At every size</h2>
                <div className={s.pair}>
                  <Sizes set={set} tone="light" />
                  <Sizes set={set} tone="dark" />
                </div>
              </section>
            </>
          )}
        </div>
        <section className={s.section} data-shot="settings">
          <h2>In Settings</h2>
          <Frames direction={direction} />
        </section>
      </main>
      <Bar />
    </div>
  )
}

const root = document.getElementById('root')
if (root !== null)
  createRoot(root).render(
    <StrictMode>
      <Lab />
    </StrictMode>,
  )
