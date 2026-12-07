import { chmodSync, existsSync, mkdtempSync, readdirSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Effect } from 'effect'
import { describe, expect, it } from 'vitest'

import { converseIn, locatedAt, setupConverse } from '../../../src/agents/tools/agentTools'
import type { Converse } from '../../../src/agents/tools/setupHealth'
import { RuntimeConfig, type RuntimeOptions } from '../../../src/store/instance/config'

/*
 * How a setup check talks to one of the person's agents' own commands (`converseIn`): fakes of them, started by their
 * shebang, in a home of the test's own. Each is started in an empty folder of its own under Althar's, written its
 * lines, read until it has said enough, and the folder taken away after; one out on the device runs as its relay says.
 */

/** A fake command in a folder of its own: a Node script that does `body`, with `fs` and `path` at hand. */
const fake = (name: string, body: string) => {
  const bin = mkdtempSync(join(tmpdir(), 'althar-setup-bin-'))
  const at = join(bin, name)
  writeFileSync(at, `#!${process.execPath}\nconst fs = require('node:fs'); const path = require('node:path');\n${body}\n`)
  chmodSync(at, 0o755)
  return { bin, at }
}

/** Answers each line it is written with what it was asked, where it runs and what its environment says; it never ends on its own. */
const ANSWERS = `
let read = ''
process.stdin.on('data', (chunk) => {
  read += chunk
  const lines = read.split('\\n')
  read = lines.pop()
  for (const line of lines)
    process.stdout.write(JSON.stringify({ asked: line, cwd: process.cwd(), quiet: process.env.QUIET ?? null, home: process.env.HOME, argv: process.argv.slice(2) }) + '\\n')
})`

const answersIn = (printed: string | undefined) =>
  (printed ?? '')
    .split('\n')
    .filter((line) => line !== '')
    .map((line) => JSON.parse(line) as { asked: string; cwd: string; quiet: string | null; home: string; argv: ReadonlyArray<string> })

// The fake commands are scripts started by their shebang, which Windows doesn't read.
describe.skipIf(process.platform === 'win32')('talking to an agent’s own command for a setup check', () => {
  it('writes it its lines in an empty folder of its own, reads until it has said enough, and takes the folder away after', async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-setup-home-'))
    const under = join(home, 'profile')
    const { bin } = fake('claude', ANSWERS)
    const converse = converseIn(home, { PATH: bin }, under)
    let given = ''
    const printed = await converse(
      'claude',
      ['-p', '--verbose'],
      (cwd) => {
        given = cwd
        return ['first', `in ${cwd}`]
      },
      (said) => answersIn(said).length === 2,
      { QUIET: '1' },
    )
    const answers = answersIn(printed)
    expect(answers.map((one) => one.asked)).toEqual(['first', `in ${given}`])
    expect(given.startsWith(join(under, 'setup-check-'))).toBe(true)
    // In the folder it was given, in the person's home, with what the check set, and the arguments as they were.
    expect(answers[0]).toMatchObject({ quiet: '1', home, argv: ['-p', '--verbose'] })
    expect(answers[0]?.cwd.endsWith(given.slice(under.length))).toBe(true)
    expect(existsSync(given)).toBe(false)
    expect(readdirSync(under)).toEqual([])
  })

  it('gives what it printed when it ends before it has said enough, never a character split between two pieces', async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-setup-home-'))
    const { bin } = fake(
      'codex',
      `process.stdout.write(Buffer.from([0x69, 0x74, 0xe2, 0x80]))
setTimeout(() => { process.stdout.write(Buffer.from([0x99, 0x73])); process.exit(0) }, 50)`,
    )
    const printed = await converseIn(home, { PATH: bin }, join(home, 'profile'))(
      'codex',
      ['app-server'],
      () => [],
      () => false,
    )
    expect(printed).toBe('it’s')
  })

  it('says nothing of one that isn’t on this computer', async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-setup-home-'))
    const empty = mkdtempSync(join(tmpdir(), 'althar-setup-bin-'))
    expect(
      await converseIn(home, { PATH: empty }, join(home, 'profile'))(
        'codex',
        ['app-server'],
        () => ['x'],
        () => true,
      ),
    ).toBeUndefined()
  })

  it('says nothing where it has no folder to run in', async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-setup-home-'))
    const file = join(home, 'a-file')
    writeFileSync(file, '')
    const { bin } = fake('codex', ANSWERS)
    expect(
      await converseIn(home, { PATH: bin }, join(file, 'under'))(
        'codex',
        [],
        () => ['x'],
        () => true,
      ),
    ).toBeUndefined()
  })

  it('asks the copy its sessions run, out on the device as its relay runs it, in the same folder', async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-setup-home-'))
    const under = join(home, 'profile')
    // The relay stands for flatpak-spawn: it is given the device's command and its arguments, and answers as that command would.
    const relay = fake('relay', ANSWERS)
    const outs: Array<{ command: string; cwd: string | undefined; quiet: string | undefined }> = []
    const located = locatedAt({
      locate: (definition) =>
        definition.id === 'codex'
          ? {
              command: '/device/bin/codex',
              whose: 'theirs',
              out: (spec) => (at) => {
                outs.push({ command: spec.command, cwd: at.cwd, quiet: at.env['QUIET'] })
                return { command: relay.at, args: ['--host', spec.command, ...spec.args] }
              },
            }
          : null,
    })
    const printed = await converseIn(home, { PATH: '/nowhere' }, under, located)(
      'codex',
      ['app-server'],
      () => ['hello'],
      (said) => answersIn(said).length === 1,
      { QUIET: 'yes' },
    )
    expect(answersIn(printed)[0]).toMatchObject({ asked: 'hello', argv: ['--host', '/device/bin/codex', 'app-server'] })
    expect(outs).toHaveLength(1)
    expect(outs[0]).toMatchObject({ command: '/device/bin/codex', quiet: 'yes' })
    expect(outs[0]?.cwd?.startsWith(join(under, 'setup-check-'))).toBe(true)
  })

  it('asks a copy found here by its path, where its sessions find it', async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-setup-home-'))
    const kept = fake('claude', ANSWERS)
    const located = locatedAt({ locate: (definition) => (definition.id === 'claude-code' ? { command: kept.at, whose: 'althar' } : null) })
    const printed = await converseIn(home, { PATH: '/nowhere' }, join(home, 'profile'), located)(
      'claude',
      [],
      () => ['hi'],
      (said) => answersIn(said).length === 1,
    )
    expect(answersIn(printed).map((one) => one.asked)).toEqual(['hi'])
  })

  it('is the runtime’s own way where it was given one, else the agents’ own commands, and none where it reads no agents', async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-setup-home-'))
    const { bin } = fake('claude', ANSWERS)
    const converseOf = (agentConfigs: RuntimeOptions['agentConfigs']) =>
      Effect.runPromise(
        setupConverse.pipe(
          Effect.provideService(RuntimeConfig, {
            worktreeRoot: tmpdir(),
            appVersion: 'test',
            deviceName: 'Host',
            ...(agentConfigs === undefined ? {} : { agentConfigs }),
          }),
        ),
      )
    expect(await converseOf(undefined)).toBeUndefined()
    const given: Converse = async () => 'given'
    expect(await converseOf({ homeDir: home, folder: join(home, 'profile'), converse: given })).toBe(given)
    const own = await converseOf({ homeDir: home, folder: join(home, 'profile'), env: { PATH: bin } })
    const printed = await own?.(
      'claude',
      [],
      () => ['hi'],
      (said) => answersIn(said).length === 1,
    )
    expect(answersIn(printed).map((one) => one.asked)).toEqual(['hi'])
  })
})
