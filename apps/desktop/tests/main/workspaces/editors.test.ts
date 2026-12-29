import { describe, expect, it } from 'vitest'

import {
  editorsInWsl,
  editorsOverSsh,
  isWorkspacePlace,
  linksInWsl,
  linksOverSsh,
  remoteSshAuthority,
} from '../../../src/main/workspaces/editors'

/*
 * A window on another computer's workspace opens the workspace's files in an editor here
 * that works on a folder over SSH, by that editor's own links; a workspace in a WSL distro on
 * this PC, in one with WSL's extension, by the distro's name.
 */

describe('opening a workspace’s files in an editor here', () => {
  it('offers only the editors here that open a folder over SSH', () => {
    const here = [
      { id: 'cursor', name: 'Cursor' },
      { id: 'xcode', name: 'Xcode' },
      { id: 'zed', name: 'Zed' },
      { id: 'finder', name: 'Finder' },
    ]
    expect(editorsOverSsh(here).map((one) => one.id)).toEqual(['cursor', 'zed'])
  })

  it('names the workspace as the person wrote it, or by its parts where a link can’t carry it', () => {
    expect(remoteSshAuthority({ target: 'runner-1' })).toBe('ssh-remote+runner-1')
    expect(remoteSshAuthority({ target: 'me@runner-1' })).toBe('ssh-remote+me@runner-1')
    const hex = remoteSshAuthority({ target: 'me@runner-1', port: 2222 }).slice('ssh-remote+'.length)
    expect(JSON.parse(Buffer.from(hex, 'hex').toString('utf8'))).toEqual({ hostName: 'runner-1', user: 'me', port: 2222 })
  })

  it('opens the folder, then the file at its line, by each editor’s links', () => {
    const ssh = { target: 'runner-1' }
    expect(linksOverSsh('cursor', ssh, '/srv/t1', '/srv/t1/src/a b.ts', 12)).toEqual([
      'cursor://vscode-remote/ssh-remote+runner-1/srv/t1',
      'cursor://vscode-remote/ssh-remote+runner-1/srv/t1/src/a%20b.ts:12',
    ])
    expect(linksOverSsh('vscode', ssh, '/srv/t1', null, null)).toEqual(['vscode://vscode-remote/ssh-remote+runner-1/srv/t1'])
    expect(linksOverSsh('zed', { target: 'me@runner-1', port: 2222 }, '/srv/t1', '/srv/t1/x.ts', null)).toEqual([
      'zed://ssh/me@runner-1:2222/srv/t1',
      'zed://ssh/me@runner-1:2222/srv/t1/x.ts:1',
    ])
    expect(linksOverSsh('xcode', ssh, '/srv/t1', null, null)).toEqual([])
  })

  it('offers, for a distro on this PC, only the editors of VS Code’s family, which open a folder through WSL', () => {
    const here = [
      { id: 'vscode', name: 'Visual Studio Code' },
      { id: 'zed', name: 'Zed' },
      { id: 'windsurf', name: 'Windsurf' },
      { id: 'explorer', name: 'File Explorer' },
    ]
    expect(editorsInWsl(here).map((one) => one.id)).toEqual(['vscode', 'windsurf'])
  })

  it('opens a distro’s folder, then its file at a line, by the distro’s name', () => {
    const wsl = { distro: 'Ubuntu-24.04', user: 'althar' }
    expect(linksInWsl('vscode', wsl, '/home/althar/t1', '/home/althar/t1/src/a#b.ts', 7)).toEqual([
      'vscode://vscode-remote/wsl+Ubuntu-24.04/home/althar/t1',
      'vscode://vscode-remote/wsl+Ubuntu-24.04/home/althar/t1/src/a%23b.ts:7',
    ])
    expect(linksInWsl('cursor', { distro: 'Debian' }, '/srv/t1', null, null)).toEqual(['cursor://vscode-remote/wsl+Debian/srv/t1'])
    expect(linksInWsl('zed', wsl, '/srv/t1', null, null)).toEqual([])
    expect(linksInWsl('explorer', wsl, '/srv/t1', null, null)).toEqual([])
  })

  it('opens only an absolute place on the workspace, and a file inside its folder', () => {
    expect(isWorkspacePlace('/srv/t1', null)).toBe(true)
    expect(isWorkspacePlace('/srv/t1', '/srv/t1/a.ts')).toBe(true)
    expect(isWorkspacePlace('srv/t1', null)).toBe(false)
    expect(isWorkspacePlace('/srv/t1', '/etc/passwd')).toBe(false)
    expect(isWorkspacePlace('/srv/t1', '/srv/t10/a.ts')).toBe(false)
    expect(isWorkspacePlace(42, null)).toBe(false)
  })
})
