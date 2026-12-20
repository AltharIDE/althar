import { randomUUID } from 'node:crypto'

import { WSL_DISTRO } from '@althar/transport-node'

import type { WslFolder } from '../../../workspaces/workspaces'

/*
 * A folder in a WSL distro, as Windows reaches it (\\wsl.localhost\Ubuntu\home\you\code\site, or \\wsl$\… as WSL called
 * it before): the distro, and its path there. Picked or dropped on New project on this PC, it's offered as a project in
 * that distro, where git, tasks and terminals run beside it rather than across a file share.
 */

/** The distro and Linux path a Windows path names, where it's in a WSL distro; null where it isn't. */
export const wslPathOf = (path: string): { readonly distro: string; readonly path: string } | null => {
  const match = /^[\\/]{2}(?:wsl\.localhost|wsl\$)[\\/]([^\\/]+)((?:[\\/][^\\/]*)*)$/i.exec(path)
  if (match === null || !WSL_DISTRO.test(match[1]!)) return null
  const parts = match[2]!.split(/[\\/]/).filter((part) => part !== '')
  if (parts.some((part) => part === '.' || part === '..' || /[\0\r\n]/.test(part))) return null
  return { distro: match[1]!, path: `/${parts.join('/')}` }
}

/** Where a folder is in its distro, as the person knows the place: under a home, from ~. */
export const whereInDistro = (path: string) => path.replace(/^\/home\/[^/]+(?=\/|$)/, '~').replace(/^\/root(?=\/|$)/, '~')

/**
 * The WSL folders picked or dropped in this run, by an id the window holds them by: the window is told the distro, the
 * folder's name and where it is, never a path main would take back from it.
 */
export const wslFolders = () => {
  const held = new Map<string, { readonly distro: string; readonly path: string }>()
  return {
    /** A folder in a distro, held: what the window is told of it. */
    hold: (distro: string, path: string): WslFolder => {
      const known = [...held].find(([, one]) => one.distro === distro && one.path === path)?.[0]
      const id = known ?? `wslfolder_${randomUUID().replaceAll('-', '')}`
      if (known === undefined) held.set(id, { distro, path })
      return { id, distro, name: path.split('/').at(-1) || distro, where: whereInDistro(path) }
    },
    /** The folder an id the window gave stands for; null for one main didn't give. */
    of: (id: unknown) => (typeof id === 'string' ? (held.get(id) ?? null) : null),
  }
}
export type WslFolders = ReturnType<typeof wslFolders>
