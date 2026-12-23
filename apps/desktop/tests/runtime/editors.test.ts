import { describe, expect, it } from 'vitest'

import { Effect } from 'effect'

import { argsAt, bundleOf, editorsHere, fileLink, fileManagerOf, openInEditor, OWN_APP, start } from '../../src/runtime/editors'
import { keychainName, thisDevice } from '@althar/runtime/device'
import { deviceWords } from '../../src/renderer/shared/words/device'
import { isGenerated } from '../../src/renderer/shared/tasks/generated'

describe('the editors here', () => {
  it('are the ones whose app is on a Mac, in the order offered, then Finder', () => {
    const installed = new Set(['/Applications/Zed.app', '/Users/me/Applications/Cursor.app'])
    expect(editorsHere('/Users/me', (path) => installed.has(path), 'darwin')).toEqual([
      { id: 'cursor', name: 'Cursor' },
      { id: 'zed', name: 'Zed' },
      { id: 'finder', name: 'Finder' },
    ])
  })

  it('on Windows and Linux, the ones whose command is there, then the system’s file manager; no Mac-only editor', () => {
    const commands = new Map([
      ['code', 'C:\\Users\\me\\AppData\\Local\\Programs\\Microsoft VS Code\\bin\\code.cmd'],
      ['zed', '/usr/bin/zed'],
    ])
    const find = (known: { cli?: { name: string } }) => (known.cli === undefined ? null : (commands.get(known.cli.name) ?? null))
    expect(editorsHere('C:\\Users\\me', () => true, 'win32', find)).toEqual([
      { id: 'vscode', name: 'VS Code' },
      { id: 'zed', name: 'Zed' },
      { id: 'explorer', name: 'File Explorer' },
    ])
    expect(
      editorsHere(
        '/home/me',
        () => true,
        'linux',
        () => null,
      ),
    ).toEqual([{ id: 'files', name: 'Files' }])
    expect(fileManagerOf('linux').name).toBe('Files')
  })

  it('tell each editor’s command a file and line the way it takes one', () => {
    expect(argsAt('goto', '/w/a.ts', 12)).toEqual(['-g', '/w/a.ts:12'])
    expect(argsAt('colon', '/w/a.ts', 12)).toEqual(['/w/a.ts:12'])
    expect(argsAt('flag', '/w/a.ts', 12)).toEqual(['--line', '12', '/w/a.ts'])
    expect(argsAt('none', '/w/a.ts', 12)).toEqual(['/w/a.ts'])
  })

  it('draw icons from a Mac app’s bundle, and none elsewhere', () => {
    expect(bundleOf('finder', '/Users/me', () => false, 'darwin')).toBe('/System/Library/CoreServices/Finder.app')
    expect(bundleOf('zed', '/Users/me', (path) => path === '/Applications/Zed.app', 'darwin')).toBe('/Applications/Zed.app')
    expect(bundleOf('zed', '/home/me', () => true, 'linux')).toBeNull()
  })

  it('open nothing for an editor they don’t know, or one a system doesn’t have, and say a command that won’t start', async () => {
    expect(await Effect.runPromise(openInEditor('emacs', '/w', null, null, 'linux'))).toBe(false)
    expect(await Effect.runPromise(openInEditor('xcode', '/w', null, null, 'linux'))).toBe(false)
    expect(await Effect.runPromise(openInEditor('emacs', '/w', null, null, 'darwin'))).toBe(false)
    expect(await Effect.runPromise(start('/nowhere/althar-no-such-editor', ['/w'], 'linux'))).toBe(false)
  })

  it('open the person’s own editor out on the device, where the sandbox has none, with paths as the device sees them', async () => {
    const started: Array<{ command: string; args: ReadonlyArray<string> }> = []
    const out = {
      find: (name: string) => (name === 'code' ? '/usr/bin/code' : null),
      start: (command: string, args: ReadonlyArray<string>) => {
        started.push({ command, args })
        return Effect.succeed(true)
      },
      path: (path: string) => path.replace('/run/flatpak/doc', '/run/user/1000/doc'),
    }
    expect(await Effect.runPromise(openInEditor('vscode', '/run/flatpak/doc/a/w', '/run/flatpak/doc/a/w/x.ts', 12, 'linux', out))).toBe(
      true,
    )
    expect(started).toEqual([
      { command: '/usr/bin/code', args: ['/run/user/1000/doc/a/w'] },
      { command: '/usr/bin/code', args: ['-g', '/run/user/1000/doc/a/w/x.ts:12'] },
    ])
    // The file manager, too, is out there: the sandbox has no desktop of its own.
    expect(await Effect.runPromise(openInEditor('files', '/run/flatpak/doc/a/w', '/run/flatpak/doc/a/w/x.ts', null, 'linux', out))).toBe(
      true,
    )
    expect(started[2]).toEqual({ command: 'xdg-open', args: ['/run/user/1000/doc/a/w'] })
    expect(await Effect.runPromise(openInEditor('emacs', '/w', null, null, 'linux', out))).toBe(false)
  })

  it('open a document, a picture or a film in the app its kind has, and nothing opening might run', async () => {
    const started: Array<ReadonlyArray<string>> = []
    const out = {
      find: () => null,
      start: (command: string, args: ReadonlyArray<string>) => {
        started.push([command, ...args])
        return Effect.succeed(true)
      },
      path: (path: string) => path.replace('/run/flatpak/doc', '/run/user/1000/doc'),
    }
    const open = (file: string | null) => Effect.runPromise(openInEditor(OWN_APP, '/w', file, null, 'linux', out))
    expect(await open('/run/flatpak/doc/a/Form.PDF')).toBe(true)
    expect(started).toEqual([['xdg-open', '/run/user/1000/doc/a/Form.PDF']])
    // An SVG's app is a browser, which runs the scripts in one; a macro's workbook, a script and an app run by being opened.
    for (const file of [null, '/w/a.svg', '/w/a.xlsm', '/w/a.sh', '/w/A.app', '/w/a.pdf.command', '/w/a.html'])
      expect(await open(file)).toBe(false)
    expect(started).toHaveLength(1)
  })

  it('refuse to hand a Windows shell a path it would read as more than a path', async () => {
    expect(await Effect.runPromise(start('C:\\x\\code.cmd', ['C:\\a "b"'], 'win32'))).toBe(false)
    expect(await Effect.runPromise(start('C:\\x\\code.cmd', ['%PATH%'], 'win32'))).toBe(false)
  })

  it('link to a file at a line with each part of its path encoded, so a # or ? stays in its name', () => {
    expect(fileLink('zed')('/w/my app/a#b?.ts', 12)).toBe('zed://file/w/my%20app/a%23b%3F.ts:12')
  })
})

describe('generated files', () => {
  it('are what a tool made: lockfiles, snapshots, minified and mapped files, build output, and files named so', () => {
    expect(
      [
        'bun.lock',
        'web/package-lock.json',
        'go.sum',
        'src/__snapshots__/a.snap',
        'app.min.js',
        'app.js.map',
        'dist/index.js',
        'api/generated/types.ts',
        'user.pb.go',
      ].map(isGenerated),
    ).toEqual([true, true, true, true, true, true, true, true, true])
    expect(['src/checkout.ts', 'README.md', 'distance.ts', 'src/build.ts'].map(isGenerated)).toEqual([false, false, false, false])
  })
})

describe('this computer, as each system calls it', () => {
  it('is a Mac with a Dock, a PC with no count on its icon, or a computer with a launcher', () => {
    expect(deviceWords('darwin')).toEqual({
      this: 'this Mac',
      This: 'This Mac',
      the: 'the Mac',
      count: 'the Dock icon',
      files: 'Finder',
      keychain: 'keychain',
    })
    expect(deviceWords('win32')).toEqual({
      this: 'this PC',
      This: 'This PC',
      the: 'the PC',
      count: null,
      files: 'File Explorer',
      keychain: 'sign-in store',
    })
    expect(deviceWords('linux')).toMatchObject({ this: 'this computer', count: 'the launcher icon' })
  })

  it('is called the same in the words the runtime writes', () => {
    for (const platform of ['darwin', 'win32', 'linux'] as const) {
      expect(thisDevice(platform)).toBe(deviceWords(platform).this)
      expect(keychainName(platform)).toBe(deviceWords(platform).keychain)
    }
  })
})
