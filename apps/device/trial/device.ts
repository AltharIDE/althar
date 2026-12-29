/*
 * althar-device itself against a real simulator (DEV-164): a lead's flow over its pipes, then its end closed as Althar's
 * would be. On a Mac with Xcode and baguette: node apps/device/trial/device.ts <althar-device> <the trial's app> <folder>
 */
import { execFileSync, spawn } from 'node:child_process'
import { mkdirSync, statSync, writeFileSync } from 'node:fs'
import { cpus, loadavg } from 'node:os'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'

const [program = '', app = '', folder = 'device-results'] = process.argv.slice(2)
const out = resolve(folder)
mkdirSync(out, { recursive: true })
const set = join(out, 'simulators')
const task = 'trial-task'
const child = spawn(program, ['--set', set], { stdio: ['pipe', 'pipe', 'inherit'] })
const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
const results: unknown[] = []
let id = 0
const ask = async (call: string, more: object = {}) => {
  const from = performance.now()
  child.stdin.write(`${JSON.stringify({ id: ++id, call, task, ...more })}\n`)
  const line = await lines.next()
  if (line.done) throw new Error(`it ended at ${call}`)
  const { ok, error } = JSON.parse(line.value)
  const said = { call, ...more, ms: Math.round(performance.now() - from), ...(error ? { error } : { ok }) }
  results.push(said)
  console.log(JSON.stringify(said).slice(0, 700))
  return { text: JSON.stringify(ok ?? null), failed: error !== undefined }
}
const failures: string[] = []
const must = (what: string, held: boolean) => {
  console.log(`${held ? 'held' : 'FAILED'}: ${what}`)
  if (!held) failures.push(what)
}
const devices = () =>
  Object.values(JSON.parse(execFileSync('xcrun', ['simctl', '--set', set, 'list', 'devices', '--json'], { encoding: 'utf8' })).devices as Record<string, { name: string; state: string }[]>).flat()

must('it starts', !(await ask('start')).failed)
for (const from = performance.now(); loadavg()[0]! > cpus().length && performance.now() - from < 420_000; ) await sleep(5_000)
must('the app goes on', !(await ask('install', { app: resolve(app) })).failed)
must('it opens and is read', (await ask('open', { app: 'dev.althar.trial' })).text.includes('Add item'))
const filled = await ask('act', { act: { do: 'fill', name: 'new-item', text: 'Crème fraîche' } })
must('a field takes text', filled.text.includes('Crème fraîche'))
must('a named button is pressed', (await ask('act', { act: { do: 'tap', name: 'Add item' } })).text.includes('2 to buy'))
must('a name not there is said', (await ask('act', { act: { do: 'tap', name: 'No such thing' } })).text.includes('"ok":false'))
must('the screen is read again', (await ask('act', { act: { do: 'look' } })).text.includes('Crème fraîche'))
must('home is pressed', (await ask('act', { act: { do: 'press', button: 'home' } })).text.includes('"ok":true'))
const shot = join(out, 'device.png')
must('a picture is taken', !(await ask('screenshot', { to: shot })).failed && statSync(shot).size > 10_000)
must('one simulator runs, in the set', devices().filter((one) => one.state === 'Booted').length === 1)

// The next one finds the simulator the last left.
const ended = new Promise((done) => child.once('exit', done))
child.stdin.end()
await ended
must('it is off once its asker goes, and kept', devices().map((one) => `${one.name} ${one.state}`).join() === `althar-${task} Shutdown`)
const again = spawn(program, ['--set', set], { stdio: ['pipe', 'inherit', 'inherit'] })
again.stdin.end(`${JSON.stringify({ id: 1, call: 'remove', task })}\n`)
await new Promise((done) => again.once('exit', done))
must('removed, nothing is left', devices().length === 0)

writeFileSync(join(out, 'device.json'), JSON.stringify(results, null, 2))
if (failures.length > 0) console.error(`failed: ${failures.join(', ')}`)
process.exit(failures.length > 0 ? 1 : 0)
