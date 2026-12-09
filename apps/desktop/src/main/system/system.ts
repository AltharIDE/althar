import { join } from 'node:path'

import { app, clipboard, nativeImage, shell } from 'electron'

// Where each editor is, from the runtime's list of them, so its icon can be drawn here.
import { bundleOf } from '../../runtime/editors'
import { readAppIcon, writeAppIcon } from './appIcon'
import { type AppIcon, DEFAULT_APP_ICON, endOf, isAppIcon, isOffered } from './appIcons'
import { tokenIn } from './clipboard'
import { answer, answerLocal } from '../ipc/ipc'
import { alertSounds, playSound } from './sounds'

/*
 * What the window asks of the system around it, which only main can reach:
 * the icon the person gave the app, shown on the Dock; an editor's icon, as
 * the Finder draws it; the Mac's alert sounds a notification can play; and a
 * token on the clipboard, while connecting a service waits for one. A window
 * on another computer's workspace reads none of this computer's editors or its
 * clipboard.
 */

export interface SystemOptions {
  /** The folder main runs from in the build, which the icons' pictures are found from. */
  readonly here: string
  readonly profile: () => string
  /** Whether a window's workspace, by its web contents' id, is this computer's. */
  readonly onThisComputer: (id: number) => boolean
}

export const answerSystem = ({ here, profile, onThisComputer }: SystemOptions) => {
  /**
   * Shows the icon on the Dock, where there is one: while Althar runs, the Dock
   * shows this rather than the app's own. A missing picture reads as an empty
   * image, which would blank the Dock, so it fails instead.
   */
  const showIcon = (icon: AppIcon) => {
    const picture = nativeImage.createFromPath(join(here, '../../resources/icons', `${icon}.png`))
    if (picture.isEmpty()) throw new Error(`Althar has no picture for the icon ${icon}.`)
    app.dock?.setIcon(picture)
    shown += 1
    untilItEnds(icon)
  }
  /** The icon shown, then where its picture is gone the default's, and where that is too, the app's own. */
  const showOrDefault = (icon: AppIcon) => {
    for (const one of [icon, DEFAULT_APP_ICON]) {
      try {
        return showIcon(one)
      } catch {
        // The next one.
      }
    }
  }
  // How many icons have gone on the Dock, so a read that a choice overtook doesn't put back what it read.
  let shown = 0

  // A season's icon on the Dock gives way to Cobalt the moment its season ends, while Althar runs through it. A timer
  // waits no more than about 24 days at once, so a longer wait is taken in turns. It goes by the icon on the Dock, the
  // one it was set for (a new one clears it), and reads nothing.
  let seasonEnds: ReturnType<typeof setTimeout> | undefined
  const untilItEnds = (icon: AppIcon) => {
    clearTimeout(seasonEnds)
    const ends = endOf(icon)
    if (ends === undefined) return
    const wait = Math.max(0, Math.min(ends.getTime() - Date.now(), 2 ** 31 - 1))
    seasonEnds = setTimeout(() => (isOffered(icon) ? untilItEnds(icon) : showOrDefault(DEFAULT_APP_ICON)), wait)
    seasonEnds.unref?.()
  }

  /** The chosen icon on the Dock at start, unless a choice went on it while the choice kept was read. */
  const showChosenIcon = async () => {
    const before = shown
    const chosen = await readAppIcon(profile())
    if (shown === before) showOrDefault(chosen)
  }

  // The icon the person chose, or null where there is no Dock to show one; and a new one, shown on the Dock, then kept. Anything else fails, and the window says so.
  answer('althar:app-icon', () => (app.dock === undefined ? null : readAppIcon(profile())))
  answer('althar:set-app-icon', async (_event, icon: unknown) => {
    if (!isAppIcon(icon) || !isOffered(icon)) throw new Error(`Althar has no icon ${String(icon)}.`)
    showIcon(icon)
    await writeAppIcon(profile(), icon)
  })

  // An editor's icon, as Finder draws it, by its id; null for one not found. Only editors Althar knows are drawn.
  answerLocal(onThisComputer, 'althar:editor-picture', async (_event, id: unknown) => {
    const path = typeof id === 'string' ? bundleOf(id) : null
    if (path === null) return null
    const picture = await nativeImage
      .createThumbnailFromPath(path, { width: 128, height: 128 })
      .catch(() => app.getFileIcon(path, { size: 'normal' }))
    return picture.isEmpty() ? null : picture.toDataURL()
  })

  // The Mac's alert sounds a notification can play, and one played once, as Settings offers them.
  answer('althar:sounds', () => alertSounds())
  answer('althar:play-sound', (_event, name: unknown) => playSound(name, undefined, () => shell.beep()))

  // A token on the clipboard, while connecting a service waits for one; anything else stays on the clipboard alone. Only this
  // computer's own windows read it: a window on a workspace draws what the workspace sends, and the person pastes there.
  answerLocal(onThisComputer, 'althar:clipboard-token', async () => tokenIn(await clipboard.readText()))

  return {
    /** The chosen icon on the Dock at start, and Cobalt once a season's chosen icon is over. */
    showChosenIcon,
  }
}
