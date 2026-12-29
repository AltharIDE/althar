import { adapterNode, asNode } from '../processes/process'
import type { McpServer } from './agentConnection'

/*
 * An MCP server started in a folder of its own. ACP has no field for one, so the agent is given a command that goes there
 * and becomes, or starts, the server: a shell's `exec` on macOS and Linux, and on Windows a few lines of Node, which
 * hand the folder and the arguments to the system as they are, with no shell to read them.
 *
 * What goes there first still runs in the agent's folder, so the server's environment is held back from it (a preload it
 * names by a relative path is the server's folder's) and set once there. Its values are never among the arguments, which
 * others on the computer can read.
 */

type Command = Pick<Extract<McpServer, { type: 'stdio' }>, 'command' | 'args' | 'env' | 'cwd'>

/** What holds the server's environment on its way: all of it on Windows, and each of its variables before its name elsewhere. */
const HELD = 'ALTHAR_SERVER_ENV'
const HELD_EACH = 'ALTHAR_SERVER_'

/** Variables a shell keeps itself, which it can't set, or not as they are. They go as they are. */
const SHELLS_OWN = /^(?:BASH\w*|EUID|LINENO|OPTIND|PPID|RANDOM|SECONDS|SHELLOPTS|UID)$/

/** The exit code of a launcher on Windows whose command isn't on this computer, as a shell's is. */
export const NOT_FOUND = 127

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
const given = JSON.parse(process.env.${HELD})
delete process.env.${HELD}
Object.assign(process.env, given)
const stop = (why, code = 1) => { console.error(why); process.exit(code) }
const isFile = (path) => { try { return statSync(path).isFile() } catch { return false } }
const known = (process.env.PATHEXT || '.COM;.EXE;.BAT;.CMD').split(';').filter(Boolean)
const endings = known.some((one) => one.toLowerCase() === extname(command).toLowerCase()) ? ['', ...known] : known
const folders = /[\\/]/.test(command) ? [cwd] : (process.env.PATH || '').split(';').filter(Boolean).map((one) => one.replace(/^"(.*)"$/, '$1'))
const found = folders.flatMap((folder) => endings.map((ending) => resolve(cwd, folder, command + ending))).find(isFile)
const program = found || (/[\\/]/.test(command) ? resolve(cwd, command) : command)
const options = { cwd, stdio: 'inherit', windowsHide: true }
let child
if (/\.(?:cmd|bat)$/i.test(program)) {
  // cmd.exe reads %NAME:from=to% over the whole line, so from one argument into the next, though no name reaches past a quote.
  if (args.some((one) => /["\r\n]/.test(one)) || /%[^%:"]*:[^%]*%/.test(args.join('"'))) stop('An argument has a character a batch file cannot be given: ' + command)
  const held = (text) => text.replace(/[()\][%!^"<>&|;,= \t*?` +
  '`' +
  String.raw`]/g, '^$&')
  const line = [held(program), ...args.map((one) => held('"' + one.replace(/\\+$/, '$&$&') + '"'))].join(' ')
  child = spawn(process.env.ComSpec || 'cmd.exe', ['/d', '/s', '/c', '"' + line + '"'], { ...options, windowsVerbatimArguments: true })
} else child = spawn(program, args, options)
child.on('error', (error) => stop(error.message, error.code === 'ENOENT' ? ${NOT_FOUND} : 1))
child.on('exit', (code) => process.exit(code === null ? 1 : code))
`

/**
 * A server's command as an agent is given it: one with a folder of its own starts there, so a path it names within that
 * folder is that folder's, whatever the session's own has there.
 */
export const startedIn = ({ command, args, env, cwd }: Command, platform: NodeJS.Platform = process.platform): Omit<Command, 'cwd'> => {
  if (cwd === undefined) return { command, args, env }
  if (platform !== 'win32') {
    const held = Object.keys(env).filter((name) => /^[A-Za-z_]\w*$/.test(name) && !SHELLS_OWN.test(name))
    const set = held.map((name) => `export ${name}="$${HELD_EACH}${name}" && unset ${HELD_EACH}${name} && `).join('')
    return {
      command: '/bin/sh',
      args: ['-c', `cd -- "$1" && shift && ${set}exec "$@"`, 'sh', cwd, command, ...args],
      env: Object.fromEntries(Object.entries(env).map(([name, value]) => [held.includes(name) ? HELD_EACH + name : name, value])),
    }
  }
  const node = { command: adapterNode(), args: ['-e', LAUNCHER, '--', cwd, command, ...args] }
  return { ...node, env: { [HELD]: JSON.stringify(env), ...asNode(node) } }
}
