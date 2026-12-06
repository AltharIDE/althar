import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'

import { StrictMode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'

import { Icon } from '@althar/ui/foundations'

import { type Moment, MOMENTS, phoneLinkOf, useRelay } from './relay'
import { Phone, type Sheet } from './Phone'
import { type Direction, type Open, relayHome, SettingsWindow } from './SettingsWindow'
import s from './lab.module.css'

/*
 * The relay lab (README.md): Reach this computer from anywhere, for the slim account, in three directions, on the app's
 * own Settings and the kit, with the phone beside it. The bar along the bottom swaps in place: the direction (A, B, C),
 * the moment (1–7), the entry points (P pair a phone, E a phone's try from away), the phone (W away, S its sheet, M
 * shown), and light or dark (T). Where the code waits on the browser, Y plays the browser confirming it.
 */

const DIRECTIONS: readonly { readonly key: Direction; readonly name: string; readonly line: string }[] = [
  {
    key: 'a',
    name: 'On your account',
    line: 'The first thing the account brings: under who you are, above your computers. Signed out, the account’s own offer says it.',
  },
  {
    key: 'b',
    name: 'Beside the phones',
    line: 'In Computers, at the head of Phones: the relay above the phones it’s for, beside Pair a phone…',
  },
  {
    key: 'c',
    name: 'A quick card',
    line: 'One press on Settings’ side and in the bar’s quick settings; its setting in Work on this Mac, above keeping it awake.',
  },
]

const SHEETS: readonly Sheet[] = [null, 'homes', 'why']

interface State {
  readonly d: Direction
  readonly m: Moment
  readonly open: Open | null
  readonly dark: boolean
  readonly pairing: boolean
  readonly sheet: Sheet
  readonly phone: boolean
}

const params = new URLSearchParams(location.search)

const read = (): State => {
  const d = DIRECTIONS.find((one) => one.key === params.get('d'))?.key ?? 'a'
  const m = MOMENTS.find((one) => one.key === params.get('m'))?.key ?? 'out'
  const sheet = params.get('sheet')
  return {
    d,
    m,
    open: params.get('s') as Open | null,
    dark: params.get('theme') === 'dark',
    pairing: params.get('pair') === '1',
    sheet: sheet === 'homes' || sheet === 'why' ? sheet : null,
    phone: params.get('phone') !== '0',
  }
}

function Lab() {
  const [state, setState] = useState(read)
  const { d, m, dark, pairing, sheet, phone } = state
  const go = (next: Partial<State>) => setState((was) => ({ ...was, ...next }))
  const model = useRelay(m, (moment) => go({ m: moment }))
  // Started away, or with a phone's try told: as the address says, once.
  useEffect(() => {
    if (params.get('away') === '1') model.setAway(true)
    if (params.get('tried') === '1') model.setTried(true)
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- once, from the address
  }, [])
  const open = state.open ?? relayHome(d)
  const { away, tried } = model.state
  useEffect(() => {
    const next = new URLSearchParams({ d, m, s: open })
    if (dark) next.set('theme', 'dark')
    if (pairing) next.set('pair', '1')
    if (sheet !== null) next.set('sheet', sheet)
    if (away) next.set('away', '1')
    if (tried) next.set('tried', '1')
    if (!phone) next.set('phone', '0')
    if (params.get('still') === '1') next.set('still', '1')
    history.replaceState(null, '', `?${next.toString()}`)
    document.documentElement.dataset.theme = dark ? 'dark' : 'light'
    document.documentElement.dataset.phone = phone ? '1' : '0'
  }, [d, m, open, dark, pairing, sheet, away, tried, phone])
  const waiting = model.state.account === 'code'
  const nextSheet = () => go({ sheet: SHEETS[(SHEETS.indexOf(sheet) + 1) % SHEETS.length] ?? null })

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement
      if (typing || event.metaKey || event.ctrlKey || event.altKey) return
      const key = event.key.toLowerCase()
      // A dialog keeps its keys, but for light or dark, the browser's confirming, and closing it again.
      if (document.querySelector('[role="dialog"]') !== null && !['t', 'y', 'p'].includes(key)) return
      if (key === 'a' || key === 'b' || key === 'c') return go({ d: key, open: null })
      const moment = MOMENTS[Number(key) - 1]
      if (moment !== undefined) return go({ m: moment.key })
      if (key === 't') return go({ dark: !dark })
      if (key === 'p') return go({ pairing: !pairing })
      if (key === 'e') return model.setTried(!tried)
      if (key === 'w') return model.setAway(!away)
      if (key === 's') return nextSheet()
      if (key === 'm') return go({ phone: !phone })
      if (key === 'y' && waiting) return model.confirm()
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  })

  const direction = DIRECTIONS.find((one) => one.key === d)!
  const link = phoneLinkOf(model.state)
  return (
    <div className={s.lab}>
      <div className={s.stage}>
        <SettingsWindow
          d={d}
          model={model}
          open={open}
          onOpen={(next) => go({ open: next })}
          pairing={pairing}
          onPairing={(next) => go({ pairing: next })}
        />
        {phone && (
          <aside className={s.side}>
            <Phone model={model} sheet={sheet} onSheet={(next) => go({ sheet: next })} />
            <span className={s.where}>
              <Icon name={away ? 'globe' : 'house'} size={13} />
              {away ? 'Away, on 5G' : 'On the Mac’s Wi-Fi'}
              {' · '}
              {link === 'home' ? 'directly' : link === 'relay' ? 'through the relay' : link === 'connecting' ? 'connecting' : 'not reached'}
            </span>
          </aside>
        )}
      </div>
      <div className={s.bar} role="toolbar" aria-label="Lab">
        <div className={s.row}>
          {DIRECTIONS.map((one) => (
            <button
              key={one.key}
              type="button"
              aria-pressed={d === one.key}
              onClick={() => go({ d: one.key, open: null })}
              title={one.line}
            >
              <kbd>{one.key.toUpperCase()}</kbd>
              {one.name}
            </button>
          ))}
          <span className={s.caption} title={direction.line}>
            {direction.line}
          </span>
          <button type="button" aria-pressed={dark} onClick={() => go({ dark: !dark })}>
            <kbd>T</kbd>
            {dark ? 'Dark' : 'Light'}
          </button>
        </div>
        <div className={s.row}>
          {MOMENTS.map((one, i) => (
            <button key={one.key} type="button" aria-pressed={m === one.key} onClick={() => go({ m: one.key })}>
              <kbd>{i + 1}</kbd>
              {one.label}
            </button>
          ))}
          <span className={s.gap} />
          {waiting && (
            <button type="button" className={s.play} onClick={model.confirm}>
              <kbd>Y</kbd>
              The browser confirms the code
            </button>
          )}
        </div>
        <div className={s.row}>
          <button type="button" aria-pressed={pairing} onClick={() => go({ pairing: !pairing })}>
            <kbd>P</kbd>
            Pair a phone
          </button>
          <button type="button" aria-pressed={tried} onClick={() => model.setTried(!tried)}>
            <kbd>E</kbd>
            The phone couldn’t reach it from away
          </button>
          <span className={s.rule} />
          <button type="button" aria-pressed={away} onClick={() => model.setAway(!away)}>
            <kbd>W</kbd>
            Phone away from Wi-Fi
          </button>
          <button type="button" aria-pressed={sheet !== null} onClick={nextSheet}>
            <kbd>S</kbd>
            Phone’s sheet: {sheet === null ? 'none' : sheet === 'homes' ? 'Homes' : 'Why'}
          </button>
          <button type="button" aria-pressed={phone} onClick={() => go({ phone: !phone })}>
            <kbd>M</kbd>
            Phone shown
          </button>
        </div>
      </div>
    </div>
  )
}

// For pictures taken headless: nothing moves, so none catches a dialog halfway in.
if (params.get('still') === '1') {
  const style = document.createElement('style')
  style.textContent = '*, *::before, *::after { animation: none !important; transition: none !important; }'
  document.head.append(style)
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Lab />
  </StrictMode>,
)
