// @vitest-environment node
import { execFileSync, spawn } from 'node:child_process'
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { startMonitor } from '../../../src/main/windows/colorScheme'

/** Whether a process runs: one that ended and that nobody has asked after doesn't. */
const runs = (pid: number) => {
  try {
    return !execFileSync('ps', ['-o', 'stat=', '-p', String(pid)], { encoding: 'utf8' }).startsWith('Z')
  } catch {
    return false
  }
}

// Linux's alone, where the desktop's settings are the portal's.
describe.skipIf(process.platform === 'win32')('the monitor of the desktop’s settings', () => {
  let folder = ''
  let gdbus = ''
  beforeEach(() => {
    folder = mkdtempSync(join(tmpdir(), 'althar-monitor-'))
    gdbus = join(folder, 'gdbus')
    // Says who it is and what it was asked, then waits, as gdbus does.
    writeFileSync(gdbus, '#!/bin/sh\necho "$$ $*"\nexec sleep 600\n')
    chmodSync(gdbus, 0o755)
  })
  afterEach(() => rmSync(folder, { recursive: true, force: true }))

  const said = (from: NodeJS.ReadableStream) =>
    new Promise<string>((resolve) => from.once('data', (bytes: Buffer) => resolve(bytes.toString().trim())))

  it('ends with an app that was killed outright', async () => {
    const module = join(import.meta.dirname, '../../../src/main/windows/colorScheme.ts')
    const app = spawn(process.execPath, [
      '--input-type=module',
      '-e',
      `const { startMonitor } = await import(${JSON.stringify(module)}); startMonitor(['--session'], ${JSON.stringify(gdbus)}).stdout.pipe(process.stdout)`,
    ])
    const [pid, ...asked] = (await said(app.stdout)).split(' ')
    expect(asked).toEqual(['monitor', '--session'])
    expect(runs(Number(pid))).toBe(true)
    app.kill('SIGKILL')
    await vi.waitFor(() => expect(runs(Number(pid))).toBe(false))
  })

  it('is gdbus itself, which a kill ends and whose own end is heard', async () => {
    const monitor = startMonitor([], gdbus)
    const ended = new Promise((resolve) => monitor.once('close', resolve))
    expect(Number((await said(monitor.stdout!)).split(' ')[0])).toBe(monitor.pid)
    monitor.kill()
    await ended
    const none = startMonitor([], join(folder, 'no-gdbus'))
    await new Promise((resolve) => none.once('close', resolve))
    expect(none.exitCode).toBe(127)
  })
})
