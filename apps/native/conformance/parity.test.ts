import { deepEqual } from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { channelGaps, keyGaps, motions, screens, settings, styleGaps } from './ledger/parity'
import { UNSEEN } from './ledger/unseen'

const missing = (all: readonly { readonly name: string; readonly native: boolean }[]) =>
  all.filter((one) => !one.native).map((one) => one.name)

test('every channel of Electron’s has its counterpart in native, and what reaches it', () => {
  deepEqual(channelGaps(), [])
})

test('every class Electron draws with is named by native, or said to be drawn otherwise', () => {
  deepEqual(styleGaps(), [])
})

test('every keyframes Electron plays is played by native', () => {
  deepEqual(missing(motions()), [])
})

test('every screen, setting and key Electron has, native has', () => {
  deepEqual(missing(screens()), [])
  deepEqual(missing(settings()), [])
  deepEqual(keyGaps(), [])
})

test('every class of the kit nothing has drawn is sorted by why, and only those', () => {
  const { styles } = JSON.parse(readFileSync(new URL('./parity.json', import.meta.url), 'utf8')) as {
    readonly styles: Readonly<Record<string, { readonly unreached?: readonly string[] }>>
  }
  const unreached = Object.entries(styles).flatMap(([module, { unreached: all = [] }]) =>
    module.startsWith('renderer/') ? [] : all.map((name) => `${module} .${name}`),
  )
  const sorted = Object.entries(UNSEEN).flatMap(([module, { elsewhere = '', unshown = '', dead = '' }]) =>
    [elsewhere, unshown, dead].flatMap((names) => names.split(' ').flatMap((name) => (name === '' ? [] : [`${module} .${name}`]))),
  )
  deepEqual(sorted.toSorted(), unreached.toSorted())
})
