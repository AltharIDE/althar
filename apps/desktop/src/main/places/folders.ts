import { stat, realpath } from 'node:fs/promises'
import { homedir } from 'node:os'

import { clonePlaceFor, findRepositories, foundIds, forWindow, placesFor, shownAt, stillFound } from '@althar/runtime/repositories'
import { words } from '@althar/words'
import { BrowserWindow, clipboard, dialog, shell } from 'electron'

import { attachedOf, clipboardPaths, pastedOf, rawFormat } from './attachments'
import { answer, answerLocal } from '../ipc/ipc'
import type { WslFolder } from '../../workspaces/workspaces'
import { wslPathOf, type WslFolders } from '../workspaces/wsl/paths'

/*
 * Folders and files the window hands the runtime, each as a grant: the
 * window never handles a path. A folder the person picked or dropped, the
 * folders of a new project, where its new repository or its clone goes, a
 * file or folder added to a message, and the repositories found where
 * people keep code (@althar/runtime/repositories), for the first screen and
 * a new project to offer, each by an id. Main tells the runtime the folder
 * (`allow`), and hands the window the grant the runtime gave; a window on
 * another computer's workspace gets none of this computer's.
 */

export interface FoldersOptions {
  /** Whether a window's workspace, by its web contents' id, is this computer's. */
  readonly onThisComputer: (id: number) => boolean
  /** Tells the runtime a folder the person chose, and returns the grant the window opens it by. */
  readonly allow: (path: string) => Promise<string | null>
  /** The WSL folders picked or dropped, held by an id for connecting their distro's workspace (workspaces/wsl/paths.ts). */
  readonly wsl: WslFolders
}

export const answerFolders = ({ onThisComputer, allow: allowHere, wsl }: FoldersOptions) => {
  /*
   * A folder in a WSL distro, picked or dropped on Windows: granted as any is, and known by its grant as the distro's,
   * so New project offers it as a project there, where its code runs beside it, rather than read across a file share.
   */
  const inDistros = new Map<string, WslFolder>()
  const allow = async (path: string) => {
    const grant = await allowHere(path)
    const there = process.platform === 'win32' ? wslPathOf(path) : null
    if (grant !== null && there !== null) inDistros.set(grant, wsl.hold(there.distro, there.path))
    return grant
  }
  answerLocal(onThisComputer, 'althar:wsl-folder', (_event, grant: unknown) =>
    typeof grant === 'string' ? (inDistros.get(grant) ?? null) : null,
  )

  answerLocal(onThisComputer, 'althar:pick-folder', async (event, purpose: unknown) => {
    const window = BrowserWindow.fromWebContents(event.sender)
    // An account's folder is often hidden, as ~/.codex-work is: those show too.
    const options =
      purpose === 'account'
        ? {
            properties: ['openDirectory' as const, 'showHiddenFiles' as const],
            message: words.main.app.folders.account,
            defaultPath: homedir(),
          }
        : { properties: ['openDirectory' as const], message: words.main.app.folders.repository }
    const result = window === null ? await dialog.showOpenDialog(options) : await dialog.showOpenDialog(window, options)
    const path = result.canceled ? undefined : result.filePaths[0]
    return path === undefined ? null : allow(path)
  })

  // Folders for a new project, several at once: a grant for each, in the order chosen.
  answerLocal(onThisComputer, 'althar:pick-folders', async (event) => {
    const window = BrowserWindow.fromWebContents(event.sender)
    const options = { properties: ['openDirectory' as const, 'multiSelections' as const], message: words.main.app.folders.projectFolders }
    const result = window === null ? await dialog.showOpenDialog(options) : await dialog.showOpenDialog(window, options)
    if (result.canceled) return []
    const grants = await Promise.all(result.filePaths.map(allow))
    return grants.filter((grant) => grant !== null)
  })

  // Where a new project's new repository goes: the folder it is made in, named after the project, and a grant for that folder.
  answerLocal(onThisComputer, 'althar:pick-place', async (event, name: unknown) => {
    const window = BrowserWindow.fromWebContents(event.sender)
    const options = {
      properties: ['openDirectory' as const, 'createDirectory' as const],
      title: words.main.app.folders.placeTitle,
      message: typeof name === 'string' && name !== '' ? words.main.app.folders.placeNamed(name) : words.main.app.folders.place,
      buttonLabel: words.main.app.folders.makeHere,
      defaultPath: homedir(),
    }
    const result = window === null ? await dialog.showOpenDialog(options) : await dialog.showOpenDialog(window, options)
    const path = result.canceled ? undefined : result.filePaths[0]
    return path === undefined ? null : allow(path)
  })

  // A folder dropped on the window, by the path the preload read from the drop: only a folder on disk gets a grant.
  answerLocal(onThisComputer, 'althar:grant-dropped', async (_event, path: unknown) => {
    if (typeof path !== 'string' || path === '') return null
    // A distro's folder is one as WSL has it: stat across its file share isn't asked.
    if (process.platform === 'win32' && wslPathOf(path) !== null) return allow(path)
    const found = await stat(path).catch(() => undefined)
    return found?.isDirectory() === true ? allow(path) : null
  })

  // A file or folder added to a message, by the path the preload read from the drop or the picker: measured, and granted where a message may carry it.
  answerLocal(onThisComputer, 'althar:attach', async (_event, path: unknown) => {
    if (typeof path !== 'string' || path === '') return null
    return attachedOf(path, allow)
  })

  // The files copied in the file manager and pasted into a message, as the clipboard names them: each as one dropped.
  answerLocal(onThisComputer, 'althar:attach-pasted', async () => {
    const paths = await clipboardPaths(async (format, raw) => {
      const type = raw ? rawFormat(format) : format
      for (const item of await clipboard.read()) {
        if (!item.types.includes(type)) continue
        const got = await item.getType(type)
        if (got instanceof Blob) return Buffer.from(await got.arrayBuffer())
      }
      return null
    }, process.platform)
    return Promise.all(paths.map((path) => pastedOf(path, allow)))
  })

  /* The repositories the first screen and a new project offer, by the id the window has for each: only these are granted by id. */
  const foundHere = foundIds()

  // The repositories where people keep code on this computer, for the first screen and a new project: each by an id, never by its path.
  answerLocal(onThisComputer, 'althar:find-repositories', async () => {
    // The end-to-end tests give a workspace of their own, so what the tester keeps isn't offered.
    const home = process.env.ALTHAR_CODE_HOME || homedir()
    const found = await findRepositories(placesFor(home, process.platform))
    return forWindow(found, home, foundHere.idOf)
  })

  // Where the person lets Althar into a folder the system keeps closed, as macOS keeps Documents and Desktop: false off a Mac, where there's no such place.
  answer('althar:open-folder-access', async () => {
    if (process.platform !== 'darwin') return false
    await shell.openExternal('x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders').catch(() => undefined)
    return true
  })

  // Where a clone for a new project goes, as the person knows the place, and a grant for it; null where there is nowhere usual, and the person is asked.
  answer('althar:clone-place', async () => {
    const home = process.env.ALTHAR_CODE_HOME || homedir()
    const places = placesFor(home, process.platform)
    const path = await clonePlaceFor(await findRepositories(places), places)
    const grant = path === null ? null : await allow(path)
    // The place is read with its links followed, as the home may not be (a Mac's /var is /private/var): each is shown from ~.
    const real = await realpath(home).catch(() => home)
    return path === null || grant === null ? null : { grant, where: shownAt(path, path.startsWith(real) ? real : home) }
  })

  // Another place for it, chosen by the person: as above, or null where they cancel.
  answer('althar:pick-clone-place', async (event) => {
    const window = BrowserWindow.fromWebContents(event.sender)
    const home = process.env.ALTHAR_CODE_HOME || homedir()
    const options = {
      properties: ['openDirectory' as const, 'createDirectory' as const],
      title: words.main.app.folders.cloneTitle,
      message: words.main.app.folders.clone,
      buttonLabel: words.main.app.folders.cloneHere,
      defaultPath: home,
    }
    const result = window === null ? await dialog.showOpenDialog(options) : await dialog.showOpenDialog(window, options)
    const path = result.canceled ? undefined : result.filePaths[0]
    const grant = path === undefined ? null : await allow(path)
    return path === undefined || grant === null ? null : { grant, where: shownAt(path, home) }
  })

  // A grant for one of them, once the person ticks or adds it: one main found, still where it was found, and nothing else.
  answerLocal(onThisComputer, 'althar:grant-found', async (_event, id: unknown) => {
    const repository = typeof id === 'string' ? foundHere.found(id) : undefined
    const path = repository === undefined ? null : await stillFound(repository)
    return path === null ? null : allow(path)
  })
}
