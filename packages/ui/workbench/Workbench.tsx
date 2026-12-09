import { type ReactNode, useEffect, useState } from 'react'

import { Kbd } from '../src/primitives/Kbd/Kbd'
import { Segmented } from '../src/primitives/Segmented/Segmented'
import { Switch } from '../src/primitives/Switch/Switch'
import { type ComputerId, computersFor } from './data'
import { DirectionA } from './DirectionA'
import { DirectionB } from './DirectionB'
import { DirectionC } from './DirectionC'
import { type Answers, type Link, WindowFrame } from './Parts'
import s from './workbench.module.css'

/*
 * The prototype's page: the window, and a bar at its foot that swaps the
 * three directions in place (A, B, C, or 1, 2, 3), with the crowded case
 * (m), the narrowest window (n) and the window on a workspace (h). Its address
 * says the same (`?d=B&m=1&n=1&on=runner-1&menu=1`), so a screenshot is
 * taken of a state by its address; `shot=1` leaves the bar out.
 */

type Direction = 'A' | 'B' | 'C'

const ABOUT: Readonly<Record<Direction, string>> = {
  A: 'Switch in place: one switcher at the start of the bar; a computer at a time, each with its own tabs.',
  B: 'Every workspace in one window: every computer’s projects side by side, each on a workspace marked on its tab.',
  C: 'Computers as tab groups: each computer’s Home tab, then its projects; its Home tab again folds them away.',
}

const params = new URLSearchParams(window.location.search)
const given = (key: string) => params.get(key)

export function Workbench() {
  const [direction, setDirection] = useState<Direction>(() =>
    ['A', 'B', 'C'].includes(given('d') ?? '') ? (given('d') as Direction) : 'A',
  )
  const [crowded, setCrowded] = useState(given('m') === '1')
  const [narrow, setNarrow] = useState(given('n') === '1')
  const [on, setOn] = useState<ComputerId>((given('on') as ComputerId | null) ?? 'here')
  const [menu, setMenu] = useState(given('menu') === '1')
  const [answers, setAnswers] = useState<Answers>({})
  const [links, setLinks] = useState<Readonly<Record<string, Link>>>({ 'build-box': 'down' })
  const computers = computersFor(crowded)
  // A computer the crowded case took away again: back to this one.
  const here = computers.some((c) => c.id === on) ? on : 'here'
  const shot = given('shot') === '1'

  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (event.metaKey || event.ctrlKey || event.altKey || target?.closest('input, textarea, [contenteditable="true"]')) return
      const pressed = event.key.toLowerCase()
      const to = ({ a: 'A', b: 'B', c: 'C', '1': 'A', '2': 'B', '3': 'C' } as const)[pressed as 'a']
      if (to !== undefined) setDirection(to)
      else if (pressed === 'm') setCrowded((was) => !was)
      else if (pressed === 'n') setNarrow((was) => !was)
      else if (pressed === 'h') setOn((was) => (was === 'here' ? 'runner-1' : 'here'))
      else return
      event.preventDefault()
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [])

  const reconnect = (id: ComputerId) => {
    setLinks((was) => ({ ...was, [id]: 'back' }))
    // oxlint-disable-next-line althar/one-clock -- a prototype's stand-in for a connection coming back
    setTimeout(() => setLinks((was) => ({ ...was, [id]: 'up' })), 1600)
  }
  const props = {
    computers,
    on: here,
    onOn: (id: ComputerId) => {
      setOn(id)
      setMenu(false)
    },
    links,
    onReconnect: reconnect,
    answers,
    onAnswer: (id: string, said: 'Allowed' | 'Denied') => setAnswers((was) => ({ ...was, [id]: said })),
    menu,
    onMenu: setMenu,
    narrow,
  }
  return (
    <div className={s.page} data-shot={shot || undefined}>
      <div className={s.stage}>
        <WindowFrame narrow={narrow}>
          {direction === 'A' ? (
            <DirectionA key={`A${crowded}`} {...props} />
          ) : direction === 'B' ? (
            <DirectionB key={`B${crowded}`} {...props} />
          ) : (
            <DirectionC key={`C${crowded}`} {...props} />
          )}
        </WindowFrame>
      </div>
      {!shot && (
        <footer className={s.foot}>
          <Segmented
            label="Direction"
            options={[
              { value: 'A', label: 'A  Switch in place', kbd: 'A' },
              { value: 'B', label: 'B  Every workspace', kbd: 'B' },
              { value: 'C', label: 'C  Tab groups', kbd: 'C' },
            ]}
            value={direction}
            onChange={setDirection}
          />
          <span className={s.about}>{ABOUT[direction]}</span>
          <Toggle label="On a workspace" kbd="H" checked={here !== 'here'} onChange={(to) => setOn(to ? 'runner-1' : 'here')} />
          <Toggle label="Crowded" kbd="M" checked={crowded} onChange={setCrowded} />
          <Toggle label="Narrow" kbd="N" checked={narrow} onChange={setNarrow} />
        </footer>
      )}
    </div>
  )
}

function Toggle({ label, kbd, checked, onChange }: { label: ReactNode; kbd: string; checked: boolean; onChange: (on: boolean) => void }) {
  return (
    <label className={s.toggle}>
      <Switch checked={checked} onChange={onChange} />
      <span>{label}</span>
      <Kbd>{kbd}</Kbd>
    </label>
  )
}
