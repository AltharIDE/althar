import { adapterNode, asNode } from '../processes/process'
import type { McpServer } from './agentConnection'

/*
 * An MCP server started in a folder of its own. ACP has no field for one, so the agent is given a command that goes there
 * and becomes, or starts, the server: a shell's `exec` on macOS and Linux, and on Windows a few lines of Node, which
 * hand the folder and the arguments to the system as they are, with no shell to read them.
 */

type Command = Pick<Extract<McpServer, { type: 'stdio' }>, 'command' | 'args' | 'env' | 'cwd'>

/**
 * What Node runs on Windows: the server's folder, its command and its arguments follow. The command is found as Windows
 * finds one, within the folder where it names a path and else on PATH, by PATHEXT. A program is started as it is. A batch
 * file (`npx.cmd`) only runs through cmd.exe, so each character that would act there is held back, and an argument no
 * batch file can be handed unchanged is refused.
 */
const LAUNCHER =
  String.raw`
const { spawn } = require('node:child_process')
const { statSync } = require('node:fs')
const { extname, resolve } = require('node:path')
const [cwd, command, ...args] = process.argv.slice(1)
if (process.versions.electron) delete process.env.ELECTRON_RUN_AS_NODE
const stop = (why) => { console.error(why); process.exit(1) }
const isFile = (path) => { try { return statSync(path).isFile() } catch { return false } }
const known = (process.env.PATHEXT || '.COM;.EXE;.BAT;.CMD').split(';').filter(Boolean)
const endings = known.some((one) => one.toLowerCase() === extname(command).toLowerCase()) ? ['', ...known] : known
const folders = /[\\/]/.test(command) ? [cwd] : (process.env.PATH || '').split(';').filter(Boolean).map((one) => one.replace(/^"(.*)"$/, '$1'))
const found = folders.flatMap((folder) => endings.map((ending) => resolve(cwd, folder, command + ending))).find(isFile)
const program = found || (/[\\/]/.test(command) ? resolve(cwd, command) : command)
const options = { cwd, stdio: 'inherit', windowsHide: true }
let child
if (/\.(?:cmd|bat)$/i.test(program)) {
  if (args.some((one) => /["\r\n]|%[^%]*:[^%]*%/.test(one))) stop('An argument has a character a batch file cannot be given: ' + command)
  const held = (text) => text.replace(/[()\][%!^"<>&|;, *?` +
  '`' +
  String.raw`]/g, '^$&')
  const line = [held(program), ...args.map((one) => held('"' + one.replace(/\\+$/, '$&$&') + '"'))].join(' ')
  child = spawn(process.env.ComSpec || 'cmd.exe', ['/d', '/s', '/c', '"' + line + '"'], { ...options, windowsVerbatimArguments: true })
} else child = spawn(program, args, options)
child.on('error', (error) => stop(error.message))
child.on('exit', (code) => process.exit(code === null ? 1 : code))
`

/**
 * A server's command as an agent is given it: one with a folder of its own starts there, so a path it names within that
 * folder is that folder's, whatever the session's own has there.
 */
export const startedIn = ({ command, args, env, cwd }: Command, platform: NodeJS.Platform = process.platform): Omit<Command, 'cwd'> => {
  if (cwd === undefined) return { command, args, env }
  if (platform !== 'win32')
    return { command: '/bin/sh', args: ['-c', 'cd -- "$1" && shift && exec "$@"', 'sh', cwd, command, ...args], env }
  const node = { command: adapterNode(), args: ['-e', LAUNCHER, '--', cwd, command, ...args] }
  return { ...node, env: { ...env, ...asNode(node) } }
}
