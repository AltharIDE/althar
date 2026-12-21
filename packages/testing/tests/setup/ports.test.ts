import { mkdtempSync, writeFileSync } from 'node:fs'
import { createServer, type Server } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from 'vite-plus/test'

import { ephemeralPorts, ownPort } from '../../src/setup/ports'
import { removeTree } from '../../src/setup/files'

/** Holds a port on every address, as a server of another test would; null where something holds it already. */
const hold = (port: number) =>
  new Promise<Server | null>((resolve) => {
    const server = createServer()
    server.once('error', () => resolve(null))
    server.listen(port, () => resolve(server))
  })
const release = (server: Server | null) => new Promise<void>((resolve) => (server === null ? resolve() : server.close(() => resolve())))

test('reads the range the system hands out by itself, and takes the usual one where none is said', async () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-ports-'))
  try {
    const file = join(root, 'ip_local_port_range')
    writeFileSync(file, '32768\t60999\n')
    expect(ephemeralPorts(file)).toEqual({ first: 32768, last: 60999 })
    writeFileSync(file, 'unreadable\n')
    expect(ephemeralPorts(file)).toEqual({ first: 49152, last: 65535 })
    expect(ephemeralPorts(join(root, 'none'))).toEqual({ first: 49152, last: 65535 })
  } finally {
    await removeTree(root)
  }
})

test('gives a free port the system never hands out by itself, so a server can take it, and take it again', async () => {
  const { first, last } = ephemeralPorts()
  const port = await ownPort()
  expect(port).toBeGreaterThanOrEqual(20_000)
  expect(port >= first && port <= last).toBe(false)
  const server = await hold(port)
  expect(server).not.toBeNull()
  await release(server)
  // Restarted on the same port, as a home its paired devices know by it.
  const again = await hold(port)
  expect(again).not.toBeNull()
  await release(again)
})

test('tries every port outside the system’s range before it says none is free', async () => {
  // The system's range up to the last two ports: those two are all a test may take.
  const range = { first: 20_000, last: 65_533 }
  const held = await Promise.all([hold(65_534), hold(65_535)])
  try {
    await expect(ownPort(range)).rejects.toThrow('No port from 20000 outside the system’s own (20000–65533) is free.')
    // One let go, it is the one given, whichever of the two it tried first.
    const [first] = held
    if (first !== null) {
      await release(first)
      held[0] = null
      expect(await ownPort(range)).toBe(65_534)
    }
  } finally {
    await Promise.all(held.map(release))
  }
  await expect(ownPort({ first: 1024, last: 65_535 })).rejects.toThrow('every port from 20000 (1024–65535)')
})
