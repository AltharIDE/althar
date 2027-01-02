import { fstatSync } from 'node:fs'
import { Socket } from 'node:net'

import { type Channels, channelsOver } from './channels'
import type { Hearing, Parent, ParentClient } from './parent'
import { followProxy } from './followProxy'
import { pipeFetch } from './pipeFetch'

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
 * Code hosts and trackers are called by the app for the runtime (pipeFetch.ts), as Chromium's network called them under
 * Electron (electronParent.ts): by the system's proxies and its certificates. What else the runtime asks of the network
 * goes over Node's own, as there. The app starts Node with `--use-system-ca`, so the certificates the system trusts, a
 * company's own among them, are trusted there too, and with a proxy it found in the variables Node follows
 * (`--use-env-proxy`), and says each change of it after (followProxy.ts). What Chromium did beyond that isn't here: a client certificate, and its revocation checks.
 */

/**
 * The descriptor the native app hands the runtime its end of their pipe on, after stdin, stdout and stderr. On Windows
 * the app hands an inherited handle as the C runtime's fd 3, as Node hands a child its fourth stdio pipe, and Node reads
 * that descriptor the same way.
 */
export const PARENT_FD = 3
/** Connections the app may have open at once: its windows, its own, the edge's, with room to spare. */
const MOST_CONNECTIONS = 64

/**
 * What the app set in the runtime's environment for the runtime's own process alone, given back as the person had it, so
 * what the runtime starts inherits what it did under Electron: Node's own variables, as `NODE_EXTRA_CA_CERTS`, which agents' Node reads and the
 * runtime's doesn't (it trusts the system's), and a registry's `NODE_AUTH_TOKEN`, the proxy the app found in the system's settings, and on Linux glibc's
 * tunables, which the app sets so the runtime's allocator gives freed memory back (glibc read them as the runtime
 * started). Node read the proxy as it started, but for `NO_PROXY`, which its fetch reads again on each call, so that one
 * stays as the app set it.
 */
const GIVEN_BACK = new Set(['HTTP_PROXY', 'http_proxy', 'HTTPS_PROXY', 'https_proxy', 'GLIBC_TUNABLES'])
/** Of Node's own, those that steer the runtime's Node, or that it reads again on each call, are never given back. */
const NODES = new Set(['NODE_OPTIONS', 'NODE_CHANNEL_FD', 'NODE_UNIQUE_ID', 'NODE_TLS_REJECT_UNAUTHORIZED'])
const givenBack = (name: string) => GIVEN_BACK.has(name) || (/^NODE_/i.test(name) && !NODES.has(name.toUpperCase()))

/** Each variable `given` names as the person had it: its value, or gone where they had none (null). */
const giveBack = (env: NodeJS.ProcessEnv, given: string | undefined) => {
  let was: unknown
  try {
    was = JSON.parse(given ?? '{}')
  } catch {
    return
  }
  if (typeof was !== 'object' || was === null || Array.isArray(was)) return
  for (const [name, value] of Object.entries(was)) {
    if (!givenBack(name)) continue
    if (value === null) delete env[name]
    else if (typeof value === 'string') env[name] = value
  }
}

/**
 * Whether a descriptor is what the app hands the runtime, where that can be read before it is opened: one end of a socket
 * pair on Unix. On Windows the app hands a pipe, and `fstat` reads a pipe there as it reads a file, so the descriptor's
 * kind is left to the socket `pipeOn` opens on it, which refuses any descriptor but a pipe's or a socket's.
 */
const isAppsPipe = (fd: number, platform: NodeJS.Platform) => platform === 'win32' || fstatSync(fd).isSocket()

/**
 * The descriptor of the pipe the native app started the runtime with: only where the app says it did (`ALTHAR_PARENT`)
 * and that descriptor is the app's kind of pipe (`isAppsPipe`). Nothing else is taken for the app: a Node started any
 * other way refuses to start, whatever its fd 3 is, rather than speak to it. What the app said is taken out of the
 * environment as it is read, so nothing the runtime starts inherits it.
 */
export const pipeHere = (env: NodeJS.ProcessEnv = process.env, fd = PARENT_FD, platform = process.platform): number => {
  const parent = env.ALTHAR_PARENT
  const given = env.ALTHAR_GIVE_BACK
  delete env.ALTHAR_PARENT
  delete env.ALTHAR_GIVE_BACK
  if (parent !== 'pipe') throw new Error('Not started by Electron or the native app: no parent to serve')
  if (!isAppsPipe(fd, platform)) throw new Error(`The native app's pipe isn't on fd ${fd}`)
  giveBack(env, given)
  return fd
}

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
  const { type, c, role, as } = said as { readonly type?: unknown; readonly c?: unknown; readonly role?: unknown; readonly as?: unknown }
  if (type !== 'open-window' && type !== 'close-window') return undefined
  if (typeof c !== 'number' || !Number.isInteger(c) || c < 1 || c > 0xffff_ffff) return undefined
  return { type, c, role: role === 'internal' ? ('internal' as const) : ('window' as const), as }
}

/** How long the runtime has to stop once the app is gone, as the app gives it (`SHUTDOWN_GRACE`): nothing else is there to end it. */
const STOPS_WITHIN_MS = 20_000

/**
 * The runtime's parent over the pipe. What the app says of connections is read here as it arrives, so the frames that
 * follow an `open-window` find their connection; the rest goes to the runtime, held until it listens.
 */
export const pipeParent = (channels: Channels, leave: () => void = () => process.exit(1)): Parent => {
  const { control } = channels
  const calls = pipeFetch((message) => control.post(message))
  const proxied = followProxy()
  let hearing: Hearing | undefined
  const said: Array<unknown> = []
  const clients: Array<ParentClient> = []
  const say = (message: unknown) => (hearing === undefined ? void said.push(message) : hearing.said(message))
  const hand = (client: ParentClient) => (hearing === undefined ? void clients.push(client) : hearing.client(client))

  control.listen((message) => {
    if (calls.heard(message) || proxied(message)) return
    const connection = connectionSaid(message)
    if (connection === undefined) return say(message)
    if (connection.type === 'close-window') return channels.shut(connection.c)
    const port = channels.count() < MOST_CONNECTIONS ? channels.open(connection.c) : undefined
    if (port === undefined) {
      // A number already in use, or one too many: refused, and closed whatever it was, so both ends agree it is.
      channels.shut(connection.c)
      return control.post({ type: 'close-window', c: connection.c })
    }
    hand({ port, role: connection.role, ...(connection.as === undefined ? {} : { as: connection.as }) })
  })
  control.closed(() => {
    calls.closed()
    say({ type: 'shutdown' })
    // One that hangs as it stops would hold the profile, and the next Althar couldn't open it.
    setTimeout(leave, STOPS_WITHIN_MS).unref()
  })

  return {
    post: (message) => control.post(message),
    listen: (given) => {
      hearing = given
      for (const message of said.splice(0)) given.said(message)
      for (const client of clients.splice(0)) given.client(client)
    },
    fetch: calls.fetch,
  }
}
