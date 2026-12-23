import type { NativeApp, NativeCall, NativeWindow } from '../../computer/protocol'
import type { ComputerWorker } from './worker'

/* oxlint-disable althar/worded -- a test fixture’s windows, as the machine’s own apps would name them */
const FIRST: NativeWindow = { pid: 21, handle: '1', app: 'Writer', title: 'Computer Writer fixture' }
const SECOND: NativeWindow = { pid: 22, handle: '2', app: 'Reader', title: 'Computer Reader fixture' }
const THIRD: NativeWindow = { pid: 23, handle: '3', app: 'Planner', title: 'Today' }
/* oxlint-enable althar/worded */
const PLANNER: NativeApp = { name: 'Planner', path: '/Applications/Planner.app', bundleId: 'com.example.planner', running: false }
const PICTURE = {
  mimeType: 'image/png',
  data: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO8B3ioAAAAASUVORK5CYII=',
} as const

/** A deterministic desktop for the application test. The native driver has its own graphical smoke. */
export const testComputerWorker = (): ComputerWorker => {
  const written = new Map<string, string>()
  let exported = ''
  const run: ComputerWorker['run'] = (call: NativeCall) => {
    const target = 'target' in call ? call.target : 'desktop'
    const key = target === 'desktop' ? target : target.handle
    switch (call.op) {
      case 'inventory':
        return Promise.resolve({ kind: 'inventory', value: { apps: [PLANNER], windows: [FIRST, SECOND] } })
      case 'launch':
        // Planner is installed and closed; no other app is.
        return call.app.name === PLANNER.name || call.app.path === PLANNER.path
          ? Promise.resolve({ kind: 'launched', windows: [THIRD] })
          : Promise.reject(new Error(`${call.app.name} didn’t open (app_not_found).`))
      case 'observe': {
        const id = '12345678-1234-1234-1234-123456789abc'
        return Promise.resolve({
          kind: 'observed',
          observation: id,
          answer: {
            text: `Observation ${id}\ne1 textbox "Note" "${written.get(key) ?? ''}"\ne2 button "${key === FIRST.handle ? 'Export' : 'Import'} note"`,
          },
          ...(call.screenshot ? { picture: PICTURE } : {}),
        })
      }
      case 'act':
        if (call.action.op === 'type') written.set(key, call.action.text)
        if (call.action.op === 'click' && 'element' in call.action.at && call.action.at.element === 'e2') {
          if (key === FIRST.handle) exported = written.get(key) ?? ''
          if (key === SECOND.handle) written.set(key, exported)
        }
        return Promise.resolve({ kind: 'acted', answer: { text: 'Input sent.' } })
    }
  }
  return { run, stop: () => Promise.resolve() }
}
