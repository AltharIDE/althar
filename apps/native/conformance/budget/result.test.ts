import { deepEqual, equal, match } from 'node:assert/strict'
import { test } from 'node:test'

import type { Sample } from './memory'
import { type App, compare, type Phase, type Result, summarise } from './result'

const phase = (name: string, mb: number): Phase => {
  const process = { role: 'window', mb, detail: {} }
  const sample = { at: 0, total: mb, runtime: 0, whole: { total: mb }, foreign: 0, processes: [process] }
  return summarise(name, [sample as unknown as Sample])
}
const result = (app: App, ...phases: ReadonlyArray<Phase>) =>
  ({
    app,
    driven: true,
    machine: { platform: 'linux' },
    measure: 'PSS',
    window: { width: 1100, height: 800 },
    seed: { version: 1 },
    phases,
  }) as unknown as Result

test('the native app is held to its share of Electron’s, in every phase', () => {
  const electron = result('electron', phase('settled', 400), phase('scrolled', 500))
  equal(compare('thread-282', electron, result('native', phase('settled', 170), phase('scrolled', 200))).passed, true)
  equal(compare('thread-282', electron, result('native', phase('settled', 170), phase('scrolled', 300))).passed, false)
})

test('a run that measured nothing, or not all the scenario has, passes no budget', () => {
  const electron = result('electron', phase('settled', 400), phase('scrolled', 500))
  deepEqual(compare('thread-282', electron, result('native', phase('settled', 170), phase('scrolled', 0))).problems, [
    'thread-282: native held nothing in the phase scrolled',
  ])
  const alike = [result('electron', phase('settled', 400)), result('native', phase('settled', 170))] as const
  equal(compare('thread-282', ...alike).problems.length, 2)
  equal(compare('ten-tasks', ...alike).passed, true)
  equal(compare('ten-tasks', result('electron'), result('native')).passed, false)
})

test('the comparison says how the functions’ order has aged, and holds it to nothing', () => {
  const [electron, native] = [result('electron', phase('settled', 400)), result('native', phase('settled', 170))]
  equal(compare('ten-tasks', electron, native).beside.length, 0)
  const { passed, beside } = compare('ten-tasks', electron, { ...native, order: { listed: 1000, gone: 60, goneFirst: 10 } })
  equal(passed, true)
  match(beside.join('\n'), /60 of 1,000 functions are gone \(6\.0%\).*WARNING/)
})

test('the software driver is left out, its files and what it holds with nothing asked of it, and each figure is said', () => {
  const alone = (total: number, driver: number, idle: number) => {
    const once = {
      anon: total - driver,
      file: driver,
      shmem: 0,
      total,
      driver,
      filesOut: total - driver,
      idle,
      held: total - driver - idle,
    }
    const process = { role: 'window', mb: total, detail: {} }
    const sample = { at: 0, total, alone: once, runtime: 0, whole: { total, alone: once }, foreign: 0, processes: [process] }
    return summarise('settled', [sample as unknown as Sample])
  }
  const { passed, rows } = compare('ten-tasks', result('electron', alone(340, 0, 0)), result('native', alone(230, 60, 20)))
  // 170 of 340 without the files alone is half; 150 of 340 is 44%.
  equal(passed, true)
  deepEqual(rows[0]?.slice(2, 4), ['340.0', '150.0'])
  deepEqual(rows[0]?.slice(6, 10), ['340.0', '170.0', '340.0', '230.0'])
})
