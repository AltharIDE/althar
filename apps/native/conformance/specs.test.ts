import { deepEqual } from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'

const root = join(import.meta.dir, '../../..')

/** The specs native.yml's list leaves out, each with where it runs instead. */
const ELSEWHERE: Readonly<Record<string, string>> = {
  longDay: 'by hand, for the hours it is given',
  longUse: 'by hand, for the minutes it is given',
  pairing: 'native-specs.yml, on a keyring of its own',
  real: 'by hand, with a real agent',
  realArtifact: 'by hand, with a real agent',
  realDay: 'by hand, on a repository of the person’s own',
  realDesktop: 'native-specs.yml, on a desktop of its own',
  realDictation: 'by hand, with a real model and voice',
  realTimings: 'by hand, with a real agent',
  realTools: 'by hand, with a real agent',
  startNow: 'e2e.yml, on Electron alone: a press held against a web page’s own animations, where native’s specs press the button itself',
  switchOnWindows: 'native-package.yml, with both apps packaged',
  theSwitch: 'native-package.yml, with both apps packaged and 0.13.0 as published',
  updatesToNative: 'native-package.yml, with both apps packaged',
  wayland: 'native-specs.yml, on a Wayland session of its own',
  workerLab: 'by hand, with a Linux machine over SSH',
}

/** The names of the list native.yml gives its shared specs. */
const listed = () => {
  const workflow = readFileSync(join(root, '.github/workflows/native.yml'), 'utf8')
  const list = /inputs\.specs \|\| '([^']+)'/.exec(workflow)?.[1]
  if (list === undefined) throw new Error('native.yml no longer lists its shared specs as this reads them.')
  return list.trim().split(/\s+/)
}

test('every shared spec is on the native app’s list, or is said to run elsewhere', () => {
  const specs = readdirSync(join(root, 'apps/desktop/e2e'))
    .filter((name) => name.endsWith('.spec.ts'))
    .map((name) => name.slice(0, -'.spec.ts'.length))
  deepEqual(
    specs.filter((name) => !listed().includes(name) && ELSEWHERE[name] === undefined),
    [],
  )
  deepEqual(
    [...listed(), ...Object.keys(ELSEWHERE)].filter((name) => !specs.includes(name)),
    [],
  )
  deepEqual(
    listed().filter((name, at, all) => all.indexOf(name) !== at || ELSEWHERE[name] !== undefined),
    [],
  )
})
