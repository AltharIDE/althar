import { readFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { randomInt } from 'node:crypto'

/** The lowest port a test takes for its own: below it are the ones services are known by. */
const LOWEST = 20_000
const HIGHEST = 65_535

/**
 * The ports the system hands out by itself: to a server listening on port 0, as every runtime's tool server does, and to
 * each outgoing connection. Linux says which in /proc; macOS and Windows keep IANA's 49152–65535 unless set otherwise.
 */
export const ephemeralPorts = (file = '/proc/sys/net/ipv4/ip_local_port_range'): PortRange => {
  try {
    const [first, last] = readFileSync(file, 'utf8').trim().split(/\s+/).map(Number)
    if (Number.isInteger(first) && Number.isInteger(last)) return { first: first as number, last: last as number }
  } catch {
    // Not Linux: the system's default range.
  }
  return { first: 49_152, last: HIGHEST }
}

export interface PortRange {
  readonly first: number
  readonly last: number
}

const free = (port: number) =>
  new Promise<boolean>((resolve) => {
    const server = createServer()
    server.once('error', () => resolve(false))
    // On every address, so a port any listener holds, on any of them, is not free.
    server.listen(port, () => server.close(() => resolve(true)))
  })

/**
 * A free port for a server a test must name before it starts, as a workspace whose address is in its pairing codes, and may
 * start again on the same port. Never one the system hands out by itself (`ephemeralPorts`): a port it gave a listener on
 * port 0 and got back is soon given to another listener, or to a connection, before the test's server takes it, and that
 * server then fails to listen (#1488, #1114). Out of that range, only a server that names the port takes it.
 */
export const ownPort = async ({ first, last }: PortRange = ephemeralPorts()): Promise<number> => {
  // Below the system's range, then above it.
  const below = Math.max(0, first - LOWEST)
  const above = Math.max(LOWEST, last + 1)
  const count = below + Math.max(0, HIGHEST - above + 1)
  if (count === 0) throw new Error(`The system hands out every port from ${LOWEST} (${first}–${last}): none is left for a test’s own.`)
  const portAt = (index: number) => (index < below ? LOWEST + index : above + index - below)
  // From a place of its own, so tests running at once seldom ask for the same one; each port once, until one is free.
  const start = randomInt(count)
  for (let step = 0; step < count; step++) {
    const port = portAt((start + step) % count)
    if (await free(port)) return port
  }
  throw new Error(`No port from ${LOWEST} outside the system’s own (${first}–${last}) is free.`)
}
