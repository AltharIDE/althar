import { posix } from 'node:path'

import type { SshWorkspaceTarget, WslWorkspaceTarget } from '../../workspaces/workspaces'
import { editorsHere } from '../../runtime/editors'

/*
 * This computer's editors, opening a workspace's files. A window on another
 * computer's workspace opens a task's folder, and a file in it at its line, in an
 * editor here that works on a folder over SSH, through the SSH the window
 * reaches the workspace by, as the person's own ~/.ssh/config has it: VS Code,
 * Cursor and Windsurf through Remote - SSH, Zed through its own remote
 * projects. Another editor here can't, so it isn't offered, and neither is
 * one for a workspace reached over HTTPS, which names no SSH host. A workspace
 * in a WSL distro on this PC opens in VS Code, Cursor and Windsurf through
 * their WSL extension, by the distro's name. Its folder opens first, then the
 * file, by the editor's own links, as this computer's own files open on a Mac.
 */

const OVER_SSH: Readonly<Record<string, { readonly scheme: string; readonly zed?: true }>> = {
  vscode: { scheme: 'vscode' },
  cursor: { scheme: 'cursor' },
  windsurf: { scheme: 'windsurf' },
  zed: { scheme: 'zed', zed: true },
}

/** The editors here that open a folder over SSH, in the order this computer's own are offered. */
export const editorsOverSsh = (
  here: ReadonlyArray<{ readonly id: string; readonly name: string }> = editorsHere(),
): ReadonlyArray<{ readonly id: string; readonly name: string }> => here.filter((one) => Object.hasOwn(OVER_SSH, one.id))

/** A host as written: a name, its user before it where there is one. */
const PLAIN = /^(?:[A-Za-z0-9._-]+@)?[A-Za-z0-9._-]+$/

/**
 * The workspace's SSH host as Remote - SSH names it: as the person wrote it, which their SSH config resolves; or, with a port
 * or anything else a link can't carry, its parts, which Remote - SSH reads from hex.
 */
export const remoteSshAuthority = (ssh: SshWorkspaceTarget): string => {
  if (ssh.port === undefined && PLAIN.test(ssh.target)) return `ssh-remote+${ssh.target}`
  const at = ssh.target.lastIndexOf('@')
  const parts = {
    hostName: ssh.target.slice(at + 1),
    ...(at === -1 ? {} : { user: ssh.target.slice(0, at) }),
    ...(ssh.port === undefined ? {} : { port: ssh.port }),
  }
  return `ssh-remote+${Buffer.from(JSON.stringify(parts), 'utf8').toString('hex')}`
}

/** A path on the workspace, each of its parts encoded, so a `#` or `?` in a name stays part of it. */
const encoded = (path: string) => path.split('/').map(encodeURIComponent).join('/')

/** Whether a place on the workspace is one to open: an absolute path, and a file in its folder. */
export const isWorkspacePlace = (folder: unknown, file: unknown): folder is string =>
  typeof folder === 'string' &&
  folder.length <= 4096 &&
  posix.isAbsolute(folder) &&
  !folder.includes('\0') &&
  (file === null ||
    (typeof file === 'string' && file.length <= 4096 && !file.includes('\0') && file.startsWith(`${posix.normalize(folder)}/`)))

/**
 * The links that open a workspace's folder, then its file at a line, in an editor here: none for an editor that can't open a
 * folder over SSH.
 */
export const linksOverSsh = (
  editor: string,
  ssh: SshWorkspaceTarget,
  folder: string,
  file: string | null,
  line: number | null,
): ReadonlyArray<string> => {
  const way = OVER_SSH[editor]
  if (way === undefined) return []
  const at = (path: string) =>
    way.zed === true
      ? `zed://ssh/${ssh.target}${ssh.port === undefined ? '' : `:${ssh.port}`}${encoded(path)}`
      : `${way.scheme}://vscode-remote/${remoteSshAuthority(ssh)}${encoded(path)}`
  return file === null ? [at(folder)] : [at(folder), `${at(file)}:${line ?? 1}`]
}

/** The editors here that open a folder in a WSL distro: those of VS Code's family, through its WSL extension. */
export const editorsInWsl = (
  here: ReadonlyArray<{ readonly id: string; readonly name: string }> = editorsHere(),
): ReadonlyArray<{ readonly id: string; readonly name: string }> =>
  here.filter((one) => Object.hasOwn(OVER_SSH, one.id) && OVER_SSH[one.id]?.zed !== true)

/** The links that open a folder in the workspace's distro, then its file at a line: none for an editor without WSL's extension. */
export const linksInWsl = (
  editor: string,
  wsl: WslWorkspaceTarget,
  folder: string,
  file: string | null,
  line: number | null,
): ReadonlyArray<string> => {
  const way = OVER_SSH[editor]
  if (way === undefined || way.zed === true) return []
  const at = (path: string) => `${way.scheme}://vscode-remote/wsl+${encodeURIComponent(wsl.distro)}${encoded(path)}`
  return file === null ? [at(folder)] : [at(folder), `${at(file)}:${line ?? 1}`]
}
