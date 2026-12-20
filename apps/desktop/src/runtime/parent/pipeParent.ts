import { Socket } from 'node:net'

import { type Channels, channelsOver } from './channels'
import type { Hearing, Parent, ParentClient } from './parent'

/*
 * The native app, as the runtime's parent (docs/plans/native.md, "Processes"). It starts the runtime on the Node it ships
 * with its end of a socket pair on fd 3, and every connection between them goes over it (channels.ts): the control
 * channel, where the two say what Electron's main and the runtime say over the parent port, with the same shapes, and
 * each window's connection to the API. A MessagePort can't cross a pipe, so `connect` doesn't either: the app says
 * `open-window`, with the number it gave the connection (`c`) and `role: 'internal'` for its own, and the runtime
 * serves that connection as Electron's `connect` would have it served. Either end closes one with `close-window`.
 *
 * Nothing else reaches a window's connection: there is no socket or pipe with a name to find, take first or reach, and
 * no secret in a file or the environment, which every agent's process can read. Node makes what it inherits beyond
 * stdin, stdout and stderr close on exec as it starts (`uv_disable_stdio_inheritance`), so the runtime's children,
 * agents, git and MCP servers among them, never have fd 3.
 *
 * The pipe closing is the app gone, crashed or not, and the runtime shuts down as if asked: nothing of Althar's runs on
 * with no app to answer for it.
 *
 * Code hosts and trackers are called over Node's own fetch here, not Chromium's (electronParent.ts). The app starts
 * Node with `--use-system-ca`, so the certificates the system trusts, a company's own among them, are trusted here too;
 * a proxy the system is set to use isn't followed, which Chromium's network did.
 */

/** The descriptor the native app hands the runtime its end of their pipe on, after stdin, stdout and stderr. */
export const PARENT_FD = 3
/** Connections the app may have open at once: its windows, its own, the edge's, with room to spare. */
const MOST_CONNECTIONS = 64

/** The app's pipe, on the descriptor it was handed; it fails where nothing was. */
export const pipeOn = (fd = PARENT_FD): Channels => {
  const socket = new Socket({ fd, readable: true, writable: true, allowHalfOpen: false })
  return channelsOver({ readable: socket, writable: socket }, (message) =>
    process.stderr.write(`A message to the app couldn’t be framed: ${String((message as { type?: unknown } | null)?.type)}\n`),
  )
}

/** What the app said of a connection: `open-window` or `close-window`, with its number, and for one opened its role. */
const connectionSaid = (said: unknown) => {
  if (typeof said !== 'object' || said === null) return undefined
  const { type, c, role } = said as { readonly type?: unknown; readonly c?: unknown; readonly role?: unknown }
  if (type !== 'open-window' && type !== 'close-window') return undefined
  if (typeof c !== 'number' || !Number.isInteger(c) || c < 1 || c > 0xffff_ffff) return undefined
  return { type, c, role: role === 'internal' ? ('internal' as const) : ('window' as const) }
}

/**
 * The runtime's parent over the pipe. What the app says of connections is read here as it arrives, so the frames that
 * follow an `open-window` find their connection; the rest goes to the runtime, held until it listens.
 */
export const pipeParent = (channels: Channels): Parent => {
  const { control } = channels
  let hearing: Hearing | undefined
  const said: Array<unknown> = []
  const clients: Array<ParentClient> = []
  const say = (message: unknown) => (hearing === undefined ? void said.push(message) : hearing.said(message))
  const hand = (client: ParentClient) => (hearing === undefined ? void clients.push(client) : hearing.client(client))

  control.listen((message) => {
    const connection = connectionSaid(message)
    if (connection === undefined) return say(message)
    if (connection.type === 'close-window') return channels.shut(connection.c)
    const port = channels.count() < MOST_CONNECTIONS ? channels.open(connection.c) : undefined
    if (port === undefined) {
      // A number already in use, or one too many: refused, and closed whatever it was, so both ends agree it is.
      channels.shut(connection.c)
      return control.post({ type: 'close-window', c: connection.c })
    }
    hand({ port, role: connection.role })
  })
  control.closed(() => say({ type: 'shutdown' }))

  return {
    post: (message) => control.post(message),
    listen: (given) => {
      hearing = given
      for (const message of said.splice(0)) given.said(message)
      for (const client of clients.splice(0)) given.client(client)
    },
    fetch: (input, init) => fetch(input, init),
  }
}
