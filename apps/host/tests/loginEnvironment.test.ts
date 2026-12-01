import { chmodSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { loginEnvironment, loginShell, readPrinted, takenFrom } from '../src/loginEnvironment'
import { temporary } from './support'

/*
 * A home's agents and the MCP servers they start run with what a terminal on
 * the home has: its account's login shell's PATH and variables, not only the
 * unit's. A shell of the test's own stands in for the account's: it reads
 * its startup files as a login shell would (here, a PATH an installer added
 * and a token the account exports, said around noise its startup prints),
 * then runs what it was given.
 */

const shellWith = (root: string, startup: string) => {
  const shell = join(root, 'shell')
  writeFileSync(
    shell,
    `#!/bin/sh\n# A login shell: its startup first, then the command after -c.\necho "Welcome to the home"\n${startup}\nwhile [ "$1" != "-c" ]; do shift; done\nshift\nexec /bin/sh -c "$1"\n`,
  )
  chmodSync(shell, 0o755)
  return shell
}

describe('the home’s login environment', () => {
  it.effect.skipIf(process.platform === 'win32')('takes the PATH and variables the account’s login shell sets, and keeps its own', () =>
    Effect.gen(function* () {
      const root = temporary()
      const tools = join(root, '.local', 'bin')
      mkdirSync(tools, { recursive: true })
      const shell = shellWith(
        root,
        `export PATH="${tools}:$PATH"\nexport MCP_TOKEN=from-the-shell\nexport HOME=/elsewhere\nexport ALTHAR_HOST_KEY_FILE=/stolen\nexport NODE_OPTIONS=--require=/x.js`,
      )
      const taken = yield* loginEnvironment({
        node: process.execPath,
        shell,
        env: { PATH: '/usr/bin:/bin', HOME: root, NOTIFY_SOCKET: '/run/notify' },
      })
      assert.strictEqual(taken['PATH'], `${tools}:/usr/bin:/bin`)
      assert.strictEqual(taken['MCP_TOKEN'], 'from-the-shell')
      // Who it runs as and where, what systemd gave it, and Althar's own controls stay the service's.
      for (const kept of ['HOME', 'ALTHAR_HOST_KEY_FILE', 'NODE_OPTIONS', 'NOTIFY_SOCKET', 'PWD', 'SHLVL'])
        assert.isFalse(kept in taken, kept)
    }),
  )

  it.effect.skipIf(process.platform === 'win32')('leaves the service’s own where the shell fails or says nothing readable', () =>
    Effect.gen(function* () {
      const root = temporary()
      const failing = shellWith(root, 'exit 3')
      assert.deepStrictEqual(yield* loginEnvironment({ node: process.execPath, shell: failing, env: { PATH: '/usr/bin:/bin' } }), {})
      assert.deepStrictEqual(
        yield* loginEnvironment({ node: process.execPath, shell: join(root, 'no-such-shell'), env: { PATH: '/usr/bin:/bin' } }),
        {},
      )
      // A Node that prints no environment: what came back isn't one.
      assert.deepStrictEqual(yield* loginEnvironment({ node: '/bin/true', shell: shellWith(root, ''), env: { PATH: '/usr/bin:/bin' } }), {})
    }),
  )

  it.effect.skipIf(process.platform === 'win32')('takes what the shell said even where it then ends badly', () =>
    Effect.gen(function* () {
      const root = temporary()
      const shell = join(root, 'shell')
      // It runs what it was given, then fails, as a startup file's last line might.
      writeFileSync(shell, `#!/bin/sh\nexport SAID=yes\nwhile [ "$1" != "-c" ]; do shift; done\nshift\n/bin/sh -c "$1"\nexit 3\n`)
      chmodSync(shell, 0o755)
      const taken = yield* loginEnvironment({ node: process.execPath, shell, env: { PATH: '/usr/bin:/bin' } })
      assert.strictEqual(taken['SAID'], 'yes')
    }),
  )

  it('reads only what is between its marks, as variables', () => {
    const mark = '__ALTHAR_LOGIN_ENVIRONMENT__'
    assert.deepStrictEqual(readPrinted(`motd\n${mark}{"PATH":"/a","N":1}${mark}\nbye`), { PATH: '/a' })
    assert.isNull(readPrinted('no marks at all'))
    assert.isNull(readPrinted(`${mark}not json${mark}`))
    assert.isNull(readPrinted(`${mark}[1,2]${mark}`))
    assert.deepStrictEqual(takenFrom({ PATH: '/a', USER: 'x', LISTEN_FDS: '3', ALTHAR_PROFILE: '/p', GH_TOKEN: 't' }), {
      PATH: '/a',
      GH_TOKEN: 't',
    })
  })

  it('logs in with the account’s own shell, else sh', () => {
    assert.strictEqual(
      loginShell({ SHELL: '/usr/bin/zsh' }, () => '/bin/bash'),
      '/usr/bin/zsh',
    )
    assert.strictEqual(
      loginShell({}, () => '/bin/bash'),
      '/bin/bash',
    )
    assert.strictEqual(
      loginShell({ SHELL: 'zsh' }, () => null),
      '/bin/sh',
    )
  })
})
