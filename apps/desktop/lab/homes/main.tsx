import { onPc } from './platform'
import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'

import { StrictMode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'

import { captionOf, COUNTS, DIRECTIONS, momentsFor } from './catalog'
import { Window } from './Window'
import { type DirectionKey, type Moment, useWorld } from './state'
import type { Count } from './world'
import s from './lab.module.css'

/*
 * The homes lab (README.md): moving between homes in the same window, in three
 * directions, on the app's own screens. The bar along the bottom swaps in
 * place: the direction (A, B, C), the moment (1–5), how many homes (H), a Mac
 * or a PC with WSL (P), a wide or narrow window (W), and light or dark (T).
 * The window itself is live: switch homes, open tabs, answer calls, connect one.
 */

interface State {
  readonly d: DirectionKey
  readonly m: Moment
  readonly n: Count
  readonly dark: boolean
  readonly narrow: boolean
}

const fit = (n: Count, m: Moment | null): Moment => momentsFor(n).find((one) => one.key === m)?.key ?? 'switch'

const read = (): State => {
  const params = new URLSearchParams(location.search)
  const d = DIRECTIONS.find((one) => one.key === params.get('d'))?.key ?? 'a'
  const n = COUNTS.find((one) => one.key === params.get('n'))?.key ?? '3'
  return { d, n, m: fit(n, params.get('m') as Moment | null), dark: params.get('theme') === 'dark', narrow: params.has('narrow') }
}

const query = (state: State, pc = onPc) => {
  const params = new URLSearchParams({ d: state.d, m: state.m, n: state.n })
  if (state.dark) params.set('theme', 'dark')
  if (state.narrow) params.set('narrow', '')
  if (pc) params.set('pc', '')
  return `?${params.toString().replaceAll('=&', '&').replace(/=$/, '')}`
}

function Live({ d, n, m }: { d: DirectionKey; n: Count; m: Moment }) {
  const [world, act] = useWorld(d, n, m)
  return <Window d={d} world={world} act={act} />
}

function Lab() {
  const [state, setState] = useState(read)
  const { d, m, n, dark, narrow } = state
  const go = (next: Partial<State>) =>
    setState((was) => {
      const n = next.n ?? was.n
      return { ...was, ...next, n, m: fit(n, next.m ?? was.m) }
    })
  useEffect(() => {
    history.replaceState(null, '', query(state))
    document.documentElement.dataset.theme = dark ? 'dark' : 'light'
  }, [state, dark])
  const moments = momentsFor(n)
  const nextCount = () => go({ n: COUNTS[(COUNTS.findIndex((one) => one.key === n) + 1) % COUNTS.length]!.key })
  const otherSystem = () => {
    location.search = query(state, !onPc)
  }
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement
      if (typing || event.metaKey || event.ctrlKey || event.altKey) return
      const key = event.key.toLowerCase()
      if (key === 'a' || key === 'b' || key === 'c') return go({ d: key })
      const moment = moments.find((one) => one.n === key)
      if (moment !== undefined) return go({ m: moment.key })
      if (key === 'h') return nextCount()
      if (key === 'p') return otherSystem()
      if (key === 'w') return go({ narrow: !narrow })
      if (key === 't') return go({ dark: !dark })
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  })
  const direction = DIRECTIONS.find((one) => one.key === d)!
  return (
    <div className={s.lab}>
      <div className={s.stage} data-narrow={narrow || undefined}>
        <Live key={`${d}${n}${m}`} d={d} n={n} m={m} />
      </div>
      <div className={s.bar} role="toolbar" aria-label="Lab">
        <div className={s.row}>
          {DIRECTIONS.map((one) => (
            <button key={one.key} type="button" aria-pressed={d === one.key} onClick={() => go({ d: one.key })}>
              <kbd>{one.key.toUpperCase()}</kbd>
              {one.name}
            </button>
          ))}
          <span className={s.rule} />
          {moments.map((one) => (
            <button key={one.key} type="button" aria-pressed={m === one.key} onClick={() => go({ m: one.key })}>
              <kbd>{one.n}</kbd>
              {one.name}
            </button>
          ))}
          <span className={s.gap} />
          <button type="button" onClick={nextCount}>
            <kbd>H</kbd>
            {COUNTS.find((one) => one.key === n)!.name}
          </button>
          <button type="button" onClick={otherSystem}>
            <kbd>P</kbd>
            {onPc ? 'PC' : 'Mac'}
          </button>
          <button type="button" onClick={() => go({ narrow: !narrow })}>
            <kbd>W</kbd>
            {narrow ? 'Narrow' : 'Wide'}
          </button>
          <button type="button" onClick={() => go({ dark: !dark })}>
            <kbd>T</kbd>
            {dark ? 'Dark' : 'Light'}
          </button>
        </div>
        <p className={s.words}>
          <span className={s.label}>Trades</span>
          {direction.trade}
        </p>
        <p className={s.words}>
          <span className={s.label}>{moments.find((one) => one.key === m)!.name}</span>
          {captionOf(d, n, m)}
        </p>
      </div>
    </div>
  )
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Lab />
  </StrictMode>,
)
