import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'

import { StrictMode, useEffect, useMemo, useState } from 'react'
import { createRoot } from 'react-dom/client'

import { LONG, MARA, type Moment, MOMENTS, SAMPLE_PICTURE, useAccount } from './account'
import { accountHome, type Direction, type Open, SettingsWindow } from './SettingsWindow'
import s from './lab.module.css'

/*
 * The account lab (README.md): your Althar account in Settings, in three directions, on the app's own Settings and the
 * kit. The bar along the bottom swaps in place: the direction (A, B, C), the moment (1–6), the longest name (L), and
 * light or dark (T). Where the code waits on the browser, Y plays the browser confirming it.
 */

const DIRECTIONS: readonly { readonly key: Direction; readonly name: string; readonly line: string }[] = [
  {
    key: 'a',
    name: 'A group of its own',
    line: 'Your account, a titled group at the top of the side list: Profile, and Signing in. Signed out, one section: Sign in.',
  },
  {
    key: 'b',
    name: 'Your card on top',
    line: 'Who you are, a card above everything on the side; it opens one page with the whole account, your picture large at its head. Signed out, the card is the way in.',
  },
  {
    key: 'c',
    name: 'Beside About',
    line: 'One quiet section in the last group, beside About Althar. The profile is read at the head of its page, and changed with Edit profile…',
  },
]

interface State {
  readonly d: Direction
  readonly m: Moment
  readonly open: Open | null
  readonly dark: boolean
  readonly long: boolean
  /** The person has a picture, to see the large one with one. */
  readonly picture: boolean
}

const read = (): State => {
  const params = new URLSearchParams(location.search)
  const d = DIRECTIONS.find((one) => one.key === params.get('d'))?.key ?? 'b'
  const m = MOMENTS.find((one) => one.key === params.get('m'))?.key ?? 'in'
  const open = params.get('s') as Open | null
  return { d, m, open, dark: params.get('theme') === 'dark', long: params.get('long') === '1', picture: params.get('picture') === '1' }
}

const write = (state: State, open: Open) => {
  const params = new URLSearchParams({ d: state.d, m: state.m, s: open })
  if (state.dark) params.set('theme', 'dark')
  if (state.long) params.set('long', '1')
  if (state.picture) params.set('picture', '1')
  if (new URLSearchParams(location.search).get('still') === '1') params.set('still', '1')
  history.replaceState(null, '', `?${params.toString()}`)
  document.documentElement.dataset.theme = state.dark ? 'dark' : 'light'
}

function Lab() {
  const [state, setState] = useState(read)
  const { d, m, dark, long, picture } = state
  const go = (next: Partial<State>) => setState((was) => ({ ...was, ...next }))
  const person = useMemo(() => ({ ...(long ? LONG : MARA), picture: picture ? SAMPLE_PICTURE : null }), [long, picture])
  const model = useAccount(m, person, (moment) => go({ m: moment }))
  // Jumping to a moment opens the account where the direction keeps it; otherwise the section stays as it was.
  const open = state.open ?? accountHome(d, model)
  const jump = (next: Partial<State>) => go({ ...next, open: null })
  useEffect(() => write(state, open), [state, open])
  const waiting = model.state.phase === 'code'
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement
      if (typing || event.metaKey || event.ctrlKey || event.altKey) return
      if (document.querySelector('[role="dialog"]') !== null && event.key !== 't' && event.key !== 'T') return
      const key = event.key.toLowerCase()
      if (key === 'a' || key === 'b' || key === 'c') return jump({ d: key })
      const moment = MOMENTS[Number(key) - 1]
      if (moment !== undefined) return jump({ m: moment.key })
      if (key === 't') return go({ dark: !dark })
      if (key === 'l') return go({ long: !long })
      if (key === 'p') return go({ picture: !picture })
      if (key === 'y' && waiting) return model.confirm()
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  })
  const direction = DIRECTIONS.find((one) => one.key === d)!
  return (
    <div className={s.lab}>
      <div className={s.stage}>
        <SettingsWindow d={d} model={model} open={open} onOpen={(next) => go({ open: next })} />
      </div>
      <div className={s.bar} role="toolbar" aria-label="Lab">
        <div className={s.row}>
          {DIRECTIONS.map((one) => (
            <button key={one.key} type="button" aria-pressed={d === one.key} onClick={() => jump({ d: one.key })} title={one.line}>
              <kbd>{one.key.toUpperCase()}</kbd>
              {one.name}
            </button>
          ))}
          <span className={s.rule} />
          {MOMENTS.map((one, i) => (
            <button key={one.key} type="button" aria-pressed={m === one.key} onClick={() => jump({ m: one.key })}>
              <kbd>{i + 1}</kbd>
              {one.label}
            </button>
          ))}
          <span className={s.gap} />
          <button type="button" aria-pressed={picture} onClick={() => go({ picture: !picture })}>
            <kbd>P</kbd>
            With a picture
          </button>
          <button type="button" aria-pressed={long} onClick={() => go({ long: !long })}>
            <kbd>L</kbd>
            Longest name
          </button>
          <button type="button" aria-pressed={dark} onClick={() => go({ dark: !dark })}>
            <kbd>T</kbd>
            {dark ? 'Dark' : 'Light'}
          </button>
        </div>
        <div className={s.row}>
          <span className={s.caption} title={direction.line}>
            {direction.line}
          </span>
          {waiting && (
            <button type="button" className={s.play} onClick={model.confirm}>
              <kbd>Y</kbd>
              The browser confirms the code
            </button>
          )}
        </div>
      </div>
    </div>
  )
}

// For pictures taken headless: nothing moves, so none catches a dialog halfway in.
if (new URLSearchParams(location.search).get('still') === '1') {
  const style = document.createElement('style')
  style.textContent = '*, *::before, *::after { animation: none !important; transition: none !important; }'
  document.head.append(style)
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Lab />
  </StrictMode>,
)
