import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '../../src/styles/global.css'

import { StrictMode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'

import { LoadMeter } from '../../src/chrome/LoadMeter/LoadMeter'
import type { LoadWorker, WorkerLook } from '../../src/chrome/LoadMeter/load'
import { AGENTS_BUSY, LOAD_BUSY, LOAD_SLOTS } from '../../src/fixtures/load'

/*
 * The worker's row in the bar's load popover, on the real meter and popover, with its load as each direction has it.
 * Keys: 0 as it is today, A to D the directions, 1 to 5 the workers, T light or dark.
 */

const LOOKS: ReadonlyArray<{ key: string; look: WorkerLook; name: string; note: string }> = [
  { key: '0', look: 'task', name: 'Today', note: 'As 0.11 has it: "At work" while it holds any task, stopped too, and that task under its name.' },
  { key: 'A', look: 'count', name: 'A · Agents of its number', note: 'One line: the worker, and its agents at work of how many it takes. Free when none are.' },
  { key: 'B', look: 'places', name: 'B · A place per agent', note: 'A, with a place for each agent it takes, those at work lit in cobalt.' },
  { key: 'C', look: 'usage', name: 'C · With CPU and memory', note: 'A, with its CPU and memory as figures, quiet beside it.' },
  { key: 'D', look: 'meters', name: 'D · CPU and memory meters', note: 'Two small meters, CPU and memory, then its agents of its number.' },
]

/** A worker as the popover lists it, in each state the brief asks for. */
const at = (id: string, name: string, running: number, atOnce: number, cpu: number, memory: number, task: string): LoadWorker => ({
  id,
  name,
  state: running === 0 ? 'free' : 'working',
  agents: { running, atOnce },
  cpu,
  memory,
  detail: running === 0 ? '41.2 GB memory free' : task,
})
const IDLE = at('w1', 'runner-1', 0, 4, 0.03, 0.18, '')
const BUSY = at('w2', 'hermes-box', 2, 6, 0.46, 0.52, 'Prototype: a short setup right after a worker connects · Althar')
const FULL = { ...at('w3', 'build-box', 4, 4, 0.91, 0.84, 'Queue failures name the jobs that failed · Althar'), state: 'full' as const }
/** Its only task is stopped: no agent at work there, a folder kept. Today's row says At work, with that task. */
const STOPPED: LoadWorker = {
  ...at('w4', 'hermes-box', 0, 6, 0.02, 0.21, ''),
  detail: 'Prototype: a short setup right after a worker connects · Althar',
}
const OFFLINE: LoadWorker = { id: 'w5', name: 'mac-mini', state: 'offline', away: '12 min', detail: 'Not connected' }

const FLEETS: ReadonlyArray<{ key: string; name: string; workers: readonly LoadWorker[]; today?: readonly LoadWorker[] }> = [
  { key: '1', name: 'Idle, busy, full, offline', workers: [BUSY, FULL, IDLE, OFFLINE] },
  { key: '2', name: 'Idle', workers: [IDLE] },
  { key: '3', name: 'Busy', workers: [BUSY] },
  { key: '4', name: 'Full', workers: [FULL] },
  {
    key: '5',
    name: 'Only a stopped task',
    workers: [STOPPED],
    // As 0.11 says it: busy while it holds the stopped task's folder.
    today: [{ ...STOPPED, state: 'working' }],
  },
]

const fromAddress = () => {
  const q = new URLSearchParams(location.search)
  return {
    look: LOOKS.find((one) => one.key === (q.get('look') ?? 'A').toUpperCase()) ?? LOOKS[1]!,
    fleet: FLEETS.find((one) => one.key === (q.get('fleet') ?? '1')) ?? FLEETS[0]!,
    dark: q.get('theme') === 'dark',
  }
}

function Lab() {
  const [state, setState] = useState(fromAddress)
  const { look, fleet, dark } = state
  useEffect(() => {
    document.documentElement.dataset.theme = dark ? 'dark' : 'light'
    const q = new URLSearchParams({ look: look.key, fleet: fleet.key, ...(dark ? { theme: 'dark' } : {}) })
    history.replaceState(null, '', `?${q}`)
  }, [look, fleet, dark])
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey) return
      const k = event.key.toUpperCase()
      const nextLook = LOOKS.find((one) => one.key === k)
      const nextFleet = FLEETS.find((one) => one.key === k && k !== '0')
      if (nextLook !== undefined) setState((was) => ({ ...was, look: nextLook }))
      else if (nextFleet !== undefined) setState((was) => ({ ...was, fleet: nextFleet }))
      else if (k === 'T') setState((was) => ({ ...was, dark: !was.dark }))
      else if (k === 'ARROWRIGHT' || k === 'ARROWLEFT') {
        const i = LOOKS.indexOf(look)
        const step = k === 'ARROWRIGHT' ? 1 : LOOKS.length - 1
        setState((was) => ({ ...was, look: LOOKS[(i + step) % LOOKS.length]! }))
      }
    }
    addEventListener('keydown', onKey)
    return () => removeEventListener('keydown', onKey)
  }, [look])
  const workers = look.look === 'task' ? (fleet.today ?? fleet.workers) : fleet.workers
  const onWorkers = fleet.workers.reduce((n, one) => n + (one.agents?.running ?? 0), 0)
  return (
    <div className="lab">
      <header className="bar">
        <span className="barName">Althar</span>
        <span className="barEnd">
          <LoadMeter
            load={LOAD_BUSY}
            agents={{ ...AGENTS_BUSY, onWorkers }}
            workers={workers}
            workerLook={look.look}
            slots={LOAD_SLOTS}
            onWorker={() => undefined}
            onOpen={() => undefined}
            onHide={() => undefined}
            open
            onOpenChange={() => undefined}
          />
        </span>
      </header>
      <p className="note">
        <strong>{look.name}</strong> · {fleet.name}
        <br />
        {look.note}
      </p>
      <nav className="switcher" aria-label="Directions">
        <span className="group">
          {LOOKS.map((one) => (
            <button key={one.key} type="button" aria-pressed={one === look} onClick={() => setState((was) => ({ ...was, look: one }))}>
              <kbd>{one.key}</kbd> {one.name.replace(/^[A-D] · /, '')}
            </button>
          ))}
        </span>
        <span className="group">
          {FLEETS.map((one) => (
            <button key={one.key} type="button" aria-pressed={one === fleet} onClick={() => setState((was) => ({ ...was, fleet: one }))}>
              <kbd>{one.key}</kbd> {one.name}
            </button>
          ))}
        </span>
        <span className="group">
          <button type="button" aria-pressed={dark} onClick={() => setState((was) => ({ ...was, dark: !was.dark }))}>
            <kbd>T</kbd> {dark ? 'Dark' : 'Light'}
          </button>
        </span>
      </nav>
    </div>
  )
}

const style = document.createElement('style')
style.textContent = `
  body { margin: 0; background: var(--n-2); color: var(--t-1); font-family: var(--font-sans, 'Inter Variable', sans-serif); }
  .lab { min-height: 100vh; }
  .bar { display: flex; align-items: center; justify-content: space-between; height: 38px; padding: 0 12px 0 84px; border-bottom: 1px solid var(--line, rgba(0,0,0,.08)); background: var(--n-1); }
  .barName { font-size: 12.5px; font-weight: 600; color: var(--t-2); }
  .barEnd { display: flex; align-items: center; gap: 8px; margin-right: 40px; }
  .note { position: fixed; left: 24px; top: 72px; width: 300px; margin: 0; font-size: 12.5px; line-height: 1.5; color: var(--t-2); }
  .note strong { color: var(--t-1); font-weight: 600; }
  .switcher { position: fixed; left: 16px; top: 160px; width: 300px; display: flex; flex-direction: column; gap: 14px; font-size: 12px; }
  .group { display: flex; flex-direction: column; align-items: flex-start; gap: 1px; }
  .switcher button { font: inherit; color: var(--t-2); background: none; border: 0; padding: 4px 8px; border-radius: 6px; cursor: pointer; }
  .switcher button[aria-pressed='true'] { background: var(--chip); color: var(--t-1); }
  .switcher kbd { font-family: var(--font-mono, monospace); font-size: 10px; color: var(--t-3); margin-right: 2px; }
`
document.head.append(style)

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Lab />
  </StrictMode>,
)
