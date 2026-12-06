import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'

import { StrictMode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'

import { Icon } from '@althar/ui/foundations'

import { type Moment, MOMENTS, phoneLinkOf, useRelay } from './relay'
import { Phone, type Sheet } from './Phone'
import { type Direction, type LabDialog, type Open, SettingsWindow } from './SettingsWindow'
import s from './lab.module.css'

/*
 * The relay lab (README.md): Reach this computer from anywhere, for the slim account, on the app's own Settings and the
 * kit, with the phone beside it. Its setting is a card on your account's page, Computers opens on a band while it's off,
 * and the dialogs that join something to this Mac offer it, all drawn three ways (A Light, B Wire, C Reach). The bar
 * swaps in place: the direction, the moment (1–7), the dialogs (P pair a phone, L add a Linux worker, H connect a home),
 * a phone's try from away (E), the phone (W away, S its sheet, M shown), the section (G your account, K Computers), and
 * light or dark (T). Where the code waits on the browser, Y plays the browser confirming it.
 */

const DIRECTIONS: readonly { readonly key: Direction; readonly name: string; readonly line: string }[] = [
  {
    key: 'a',
    name: 'Light',
    line: 'Althar’s light rises in the card as it comes on. Computers’ band takes you to your account, the card lit there.',
  },
  {
    key: 'b',
    name: 'Wire',
    line: 'This Mac, the relay and your phone, drawn as Connect a home draws a connection. Computers’ band acts in place.',
  },
  {
    key: 'c',
    name: 'Reach',
    line: 'Rings of reach around this Mac’s print, out past the edges once it’s on. Computers’ band acts in place, and stays.',
  },
]

const SHEETS: readonly Sheet[] = [null, 'homes', 'why']
const DIALOGS: readonly { readonly key: string; readonly dialog: Exclude<LabDialog, null>; readonly name: string }[] = [
  { key: 'p', dialog: 'phone', name: 'Pair a phone' },
  { key: 'l', dialog: 'worker', name: 'Add a Linux worker' },
  { key: 'h', dialog: 'home', name: 'Connect a home' },
]

interface State {
  readonly d: Direction
  readonly m: Moment
  readonly open: Open
  readonly dark: boolean
  readonly dialog: LabDialog
  readonly sheet: Sheet
  readonly phone: boolean
}

const params = new URLSearchParams(location.search)

const read = (): State => {
  const d = DIRECTIONS.find((one) => one.key === params.get('d'))?.key ?? 'a'
  const m = MOMENTS.find((one) => one.key === params.get('m'))?.key ?? 'off'
  const sheet = params.get('sheet')
  const dialog = DIALOGS.find((one) => one.dialog === params.get('dialog'))?.dialog ?? null
  return {
    d,
    m,
    open: (params.get('s') as Open | null) ?? 'account',
    dark: params.get('theme') === 'dark',
    dialog,
    sheet: sheet === 'homes' || sheet === 'why' ? sheet : null,
    phone: params.get('phone') !== '0',
  }
}

function Lab() {
  const [state, setState] = useState(read)
  const { d, m, open, dark, dialog, sheet, phone } = state
  const go = (next: Partial<State>) => setState((was) => ({ ...was, ...next }))
  const model = useRelay(m, (moment) => go({ m: moment }))
  // Started away, or with a phone's try told: as the address says, once.
  useEffect(() => {
    if (params.get('away') === '1') model.setAway(true)
    if (params.get('tried') === '1') model.setTried(true)
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- once, from the address
  }, [])
  const { away, tried } = model.state
  useEffect(() => {
    const next = new URLSearchParams({ d, m, s: open })
    if (dark) next.set('theme', 'dark')
    if (dialog !== null) next.set('dialog', dialog)
    if (sheet !== null) next.set('sheet', sheet)
    if (away) next.set('away', '1')
    if (tried) next.set('tried', '1')
    if (!phone) next.set('phone', '0')
    if (params.get('still') === '1') next.set('still', '1')
    history.replaceState(null, '', `?${next.toString()}`)
    document.documentElement.dataset.theme = dark ? 'dark' : 'light'
    document.documentElement.dataset.phone = phone ? '1' : '0'
  }, [d, m, open, dark, dialog, sheet, away, tried, phone])
  const waiting = model.state.account === 'code'
  const nextSheet = () => go({ sheet: SHEETS[(SHEETS.indexOf(sheet) + 1) % SHEETS.length] ?? null })

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement
      if (typing || event.metaKey || event.ctrlKey || event.altKey) return
      const key = event.key.toLowerCase()
      const toDialog = DIALOGS.find((one) => one.key === key)
      // A dialog keeps its keys, but for light or dark, the browser's confirming, and the dialogs' own.
      if (document.querySelector('[role="dialog"]') !== null && !['t', 'y'].includes(key) && toDialog === undefined) return
      if (key === 'a' || key === 'b' || key === 'c') return go({ d: key })
      const moment = MOMENTS[Number(key) - 1]
      if (moment !== undefined) return go({ m: moment.key })
      if (toDialog !== undefined) return go({ dialog: dialog === toDialog.dialog ? null : toDialog.dialog })
      if (key === 't') return go({ dark: !dark })
      if (key === 'g') return go({ open: 'account' })
      if (key === 'k') return go({ open: 'computers' })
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
          dialog={dialog}
          onDialog={(next) => go({ dialog: next })}
        />
        {phone && (
          <aside className={s.side} aria-label="Beside the window">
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
            <button key={one.key} type="button" aria-pressed={d === one.key} onClick={() => go({ d: one.key })} title={one.line}>
              <kbd>{one.key.toUpperCase()}</kbd>
              {one.name}
            </button>
          ))}
          <span className={s.caption} title={direction.line}>
            {direction.line}
          </span>
          <button type="button" aria-pressed={open === 'account'} onClick={() => go({ open: 'account' })}>
            <kbd>G</kbd>
            Your account
          </button>
          <button type="button" aria-pressed={open === 'computers'} onClick={() => go({ open: 'computers' })}>
            <kbd>K</kbd>
            Computers
          </button>
          <span className={s.rule} />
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
          {DIALOGS.map((one) => (
            <button
              key={one.key}
              type="button"
              aria-pressed={dialog === one.dialog}
              onClick={() => go({ dialog: dialog === one.dialog ? null : one.dialog })}
            >
              <kbd>{one.key.toUpperCase()}</kbd>
              {one.name}
            </button>
          ))}
          <button type="button" aria-pressed={tried} onClick={() => model.setTried(!tried)}>
            <kbd>E</kbd>
            The phone couldn’t reach it from away
          </button>
          <span className={s.rule} />
          <button type="button" aria-pressed={away} onClick={() => model.setAway(!away)}>
            <kbd>W</kbd>
            Phone away
          </button>
          <button type="button" aria-pressed={sheet !== null} onClick={nextSheet}>
            <kbd>S</kbd>
            Its sheet: {sheet === null ? 'none' : sheet === 'homes' ? 'Homes' : 'Why'}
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
