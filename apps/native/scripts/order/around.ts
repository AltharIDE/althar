/**
 * Goes around the app as a person would, for record.ts: Home, the finder, Settings, each of a project's rooms, and a
 * task's conversation, a file it names, its outputs and its graph. The app's command is what it is given.
 */
import { mkdirSync } from 'node:fs'
import { join, resolve } from 'node:path'

import { chooseDisplay, displayEnv, onPath, startXvfb } from '../../../desktop/scripts/display.ts'
import { scenarioNamed } from '../../conformance/budget/scenarios.ts'

const command = process.argv.slice(2)
if (command.length === 0) throw new Error('around.ts takes the command that starts the app')
const out = resolve(import.meta.dirname, '../../conformance/out/order')
mkdirSync(out, { recursive: true })

const display = chooseDisplay(process.platform, process.env, (name) => onPath(name))
if (display.kind === 'fail') throw new Error(display.message)
const screen = display.kind === 'xvfb' ? startXvfb(display.program) : undefined
if (screen !== undefined) {
  const env = displayEnv(display, process.env, { display: await screen.ready, authority: screen.authority })
  for (const [name, value] of Object.entries(env))
    if (value === undefined) delete process.env[name]
    else process.env[name] = value
}

const { seeded } = await import('../../conformance/budget/seed.ts')
const { NATIVE_RUNTIME, nativeDriver } = await import('../../conformance/budget/native.ts')

const scenario = scenarioNamed('ten-tasks')
if (scenario === undefined) throw new Error('No scenario ten-tasks')
const facts = await seeded(scenario, resolve(out, '../budget'), false)
const project = facts.projects[0]?.id
const thread = facts.tasks[0]?.threadId
if (project === undefined || thread === undefined) throw new Error('Nothing in the seeded profile')

const driver = nativeDriver(facts, { width: 1100, height: 800 }, { command, runtime: NATIVE_RUNTIME, log: join(out, 'around.log') })
try {
  await driver.launch()
  for (const asked of [
    'open home',
    'finder',
    'finder',
    ...['general', 'appearance', 'agents'].map((section) => `open settings ${section}`),
    ...['talk', 'board', 'both', 'automations', 'artifacts', 'settings'].map((room) => `go #/projects/${project}?room=${room}`),
    `open thread ${thread}`,
    'click label:"Tell Claude Code something"',
    ...'words'.split('').map((letter) => `key ${letter}`),
    'click label:"Open src/checkout.ts"',
    'click label:"Outputs o"',
    'click label:"Graph g"',
    'appearance dark',
    'appearance light',
  ]) {
    await driver.ask(asked)
    await driver.ask('still')
  }
} finally {
  await driver.close()
  screen?.stop()
}
