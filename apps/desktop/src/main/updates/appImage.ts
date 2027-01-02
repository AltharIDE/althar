import { execFileSync, spawn } from 'node:child_process'
import { closeSync, copyFileSync, fsyncSync, openSync, renameSync, rmSync } from 'node:fs'
import { readdir, rm } from 'node:fs/promises'
import { basename, dirname, isAbsolute, join } from 'node:path'

/*
 * An AppImage's update put in place in one step. electron-updater removes the AppImage that runs before it moves the new one
 * there, so a full disk, or the power gone between the two, left no Althar at all. Here one of the two is there whenever it stops,
 * as in the native app (apps/native/crates/shell/src/updates/install.rs).
 */

/** What is brought from another disk is beside its place by this name until it is whole. */
const comingTo = (place: string) => join(dirname(place), `.${basename(place)}.new`)
const VERSION = /\d+\.\d+\.\d+/

/**
 * Removes what an update left beside the AppImage that runs, the power gone or Althar killed as it was copied: by that one's
 * name, whatever version either's says.
 */
const clearLeft = async (running: string) => {
  const [before = '', after] = basename(comingTo(running)).split(VERSION)
  for (const name of await readdir(dirname(running))) {
    const left = after === undefined ? name === before : name.startsWith(before) && name.endsWith(after) && VERSION.test(name)
    if (left) await rm(join(dirname(running), name), { force: true })
  }
}

/** Gives a file another's place; from another disk it is brought beside it first, whole. */
export const takePlace = (brought: string, place: string): void => {
  try {
    return renameSync(brought, place)
  } catch {
    // Another disk, most often: what else is wrong shows below.
  }
  const coming = comingTo(place)
  try {
    copyFileSync(brought, coming)
    // On the disk before it has the name: else, the power gone, the name could be of an empty file.
    const file = openSync(coming, 'r')
    try {
      fsyncSync(file)
    } finally {
      closeSync(file)
    }
    renameSync(coming, place)
  } catch (error) {
    rmSync(coming, { force: true })
    throw error
  }
  rmSync(brought, { force: true })
}

/** Where the new one goes, as electron-updater has it: in place of the one that runs, unless its name has a version. */
const placeOf = (running: string, brought: string): string =>
  VERSION.test(basename(running)) ? join(dirname(running), basename(brought)) : running

/** What of electron-updater's AppImage updater this has: what came down, and how it is put in place. */
interface AppImageUpdater {
  readonly installerPath: string | null
  doInstall(options: { readonly isForceRunAfter: boolean }): boolean
  emit(event: 'appimage-filename-updated', path: string): unknown
  emit(event: 'error', error: Error): unknown
}

/** Has electron-updater put an AppImage's update in place so. It passes what this throws to its `error`. */
export const putsInOneStep = (updater: object, running = process.env.APPIMAGE): void => {
  const appImage = updater as AppImageUpdater
  // A folder that can't be read or written keeps it: the next update takes its place.
  if (running !== undefined && isAbsolute(running)) void clearLeft(running).catch(() => undefined)
  appImage.doInstall = ({ isForceRunAfter }) => {
    if (running === undefined || !isAbsolute(running)) throw new Error(`APPIMAGE isn’t the path of the AppImage that runs: ${running}`)
    const brought = appImage.installerPath
    if (brought === null) throw new Error('Nothing came down to install')
    const place = placeOf(running, brought)
    takePlace(brought, place)
    if (place !== running) {
      rmSync(running, { force: true })
      appImage.emit('appimage-filename-updated', place)
    }
    // Run once to put itself in the desktop's menus, as electron-updater has it.
    const env = { ...process.env, APPIMAGE_SILENT_INSTALL: 'true' }
    // One that can't start is said, not thrown: the update is in place, for the person to open.
    if (isForceRunAfter) {
      const next = spawn(place, [], { env, detached: true, stdio: 'ignore' })
      next.on('error', (error) => appImage.emit('error', error))
      next.unref()
    }
    // oxlint-disable-next-line althar/off-the-thread -- Althar is quitting, its windows gone, and ends once this has.
    else execFileSync(place, [], { env: { ...env, APPIMAGE_EXIT_AFTER_INSTALL: 'true' } })
    return true
  }
}
