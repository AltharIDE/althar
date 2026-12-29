import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { startedIn } from '../../src/connection/agentConnection'

/* A server with a folder of its own starts there, whatever folder its agent works in (`startedIn`). */

/** A folder named with a space and a quote, whose `tools/mcp.js` says which one it is of, and what it was given. */
const holding = (which: string) => {
  const root = mkdtempSync(join(tmpdir(), `althar it's ${which} `))
  mkdirSync(join(root, 'tools'))
  writeFileSync(
    join(root, 'tools', 'mcp.js'),
    `console.log(JSON.stringify([${JSON.stringify(which)}, ...process.argv.slice(2), process.env.DOCS]))`,
  )
  return root
}

describe('a server started in a folder of its own', () => {
  it.skipIf(process.platform === 'win32')(
    'runs the checkout’s script, from a review’s copy with another version of it or beside one',
    () => {
      const checkout = holding('checkout')
      const copy = holding('copy')
      const given = ['./tools/mcp.js', 'two words', '$HOME; "x"', '']
      const { command, args } = startedIn({ command: process.execPath, args: given, cwd: checkout })
      for (const cwd of [copy, tmpdir()])
        expect(JSON.parse(execFileSync(command, [...args], { cwd, env: { DOCS: 'kept' }, encoding: 'utf8' }))).toEqual([
          'checkout',
          ...given.slice(1),
          'kept',
        ])
    },
  )

  it('goes there through cmd.exe on Windows, what it would act on in an argument held back', () => {
    expect(startedIn({ command: 'npx', args: ['-y', 'docs', 'a&b', 'a & b'], cwd: 'C:\\my work' }, 'win32')).toEqual({
      command: 'cmd.exe',
      args: ['/d', '/c', 'cd', '/d', 'C:\\my work', '&&', 'npx', '-y', 'docs', 'a^&b', 'a & b'],
    })
  })

  it('is as it is with none', () => {
    expect(startedIn({ command: 'npx', args: ['-y', 'docs'] })).toEqual({ command: 'npx', args: ['-y', 'docs'] })
  })
})
