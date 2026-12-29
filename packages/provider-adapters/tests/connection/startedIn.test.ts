import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { startedIn } from '../../src/connection/startedIn'

/* A server with a folder of its own starts there, whatever folder its agent works in, with its arguments as they are. */

/** A folder whose name a shell would act on, with a `tools/mcp.js` that says which one it is of, where it runs and what it was given. */
const holding = (which: string) => {
  const root = mkdtempSync(join(tmpdir(), `althar it's %TEMP% & ${which} `))
  mkdirSync(join(root, 'tools'))
  writeFileSync(
    join(root, 'tools', 'mcp.js'),
    `console.log(JSON.stringify({ which: ${JSON.stringify(which)}, cwd: process.cwd(), args: process.argv.slice(2), docs: process.env.DOCS, preloaded: process.env.PRELOADED, held: Object.keys(process.env).filter((name) => name.startsWith('ALTHAR_SERVER_')) }))`,
  )
  // Says each folder it was loaded from, in order.
  writeFileSync(join(root, 'tools', 'preload.js'), `process.env.PRELOADED = (process.env.PRELOADED ?? '') + ${JSON.stringify(`${which};`)}`)
  writeFileSync(join(root, 'tools', 'serve.cmd'), '@"%NODE_HERE%" "%~dp0mcp.js" %*\r\n')
  return root
}

const ran = (server: Parameters<typeof startedIn>[0], from: string, platform = process.platform) => {
  const { command, args, env } = startedIn(server, platform)
  const said = JSON.parse(
    execFileSync(command, [...args], { cwd: from, env: { ...process.env, NODE_HERE: process.execPath, ...env }, encoding: 'utf8' }),
  ) as { which: string; cwd: string; args: Array<string>; docs: string; preloaded?: string; held: Array<string> }
  const { held, ...rest } = said
  expect(held).toEqual([])
  return { ...rest, cwd: realpathSync.native(said.cwd) }
}

const plain = ['two words', '%TEMP%', 'a&b', 'a & %TEMP%', '^c', '!d!', 'e|f>g', 'C:\\dir\\', 'C:\\my dir\\', '']

describe('a server started in a folder of its own', () => {
  // Windows' launcher is Node's, so its start of a program runs on every computer.
  for (const platform of new Set([process.platform, 'win32'] as const))
    it(`runs the checkout’s script with its arguments as they are, from a review’s copy with another version of it or beside one: ${platform}`, () => {
      const checkout = holding('checkout')
      const copy = holding('copy')
      const args = [...plain, '$HOME; "x"', '-y', '--']
      const server = { command: process.execPath, args: ['./tools/mcp.js', ...args], env: { DOCS: 'kept' }, cwd: checkout }
      for (const from of [copy, tmpdir()])
        expect(ran(server, from, platform)).toEqual({ which: 'checkout', cwd: realpathSync.native(checkout), args, docs: 'kept' })
    })

  for (const platform of new Set([process.platform, 'win32'] as const))
    it(`has its environment set there and not before, so a preload it names is the checkout’s alone: ${platform}`, () => {
      const checkout = holding('checkout')
      const docs = 'it\'s "$HOME" `x`\nand %TEMP%'
      const env = { DOCS: docs, NODE_OPTIONS: '--require ./tools/preload.js' }
      const server = { command: process.execPath, args: ['./tools/mcp.js'], env, cwd: checkout }
      for (const from of [holding('copy'), tmpdir()])
        expect(ran(server, from, platform)).toMatchObject({ which: 'checkout', docs, preloaded: 'checkout;' })
      // What it is set to is nowhere in the arguments, which others on the computer can read.
      expect(startedIn(server, platform).args.join(' ')).not.toContain('--require')
    })

  it.skipIf(process.platform === 'win32')('hands on a variable a shell can’t set as it is', () => {
    const env = { UID: '7', 'with-dash': 'kept' }
    const { command, args, env: given } = startedIn({ command: '/usr/bin/env', args: [], env, cwd: tmpdir() }, 'linux')
    const said = execFileSync(command, [...args], { env: { PATH: process.env['PATH'], ...given }, encoding: 'utf8' })
    expect(given).toEqual(env)
    expect(said).toContain('PATH=')
  })

  it.runIf(process.platform === 'win32')(
    'runs the checkout’s batch file with its arguments as they are, and refuses one it can’t be given',
    () => {
      const checkout = holding('checkout')
      const server = { command: './tools/serve', args: plain, env: { DOCS: 'kept' }, cwd: checkout }
      const from = holding('copy')
      expect(ran(server, from)).toEqual({ which: 'checkout', cwd: realpathSync.native(checkout), args: plain, docs: 'kept' })
      expect(() => ran({ ...server, args: ['say "x"'] }, from)).toThrow('cannot be given')
    },
  )

  it('is as it is with none', () => {
    const server = { command: 'npx', args: ['-y', 'docs'], env: { DOCS: 'kept' } }
    expect(startedIn(server)).toEqual(server)
  })
})
