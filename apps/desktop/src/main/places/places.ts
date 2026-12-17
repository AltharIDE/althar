import { homedir } from 'node:os'
import { dirname } from 'node:path'

import { chosenWorktrees, taskRoot } from '@althar/runtime/locations'
import { words } from '@althar/words'
import { BrowserWindow, dialog, shell } from 'electron'

import type { TaskFolders } from '../preferences/appPreferences'
import type { HeldPreferences } from '../preferences/heldPreferences'
import { answer, answerLocal } from '../ipc/ipc'
import { locations as locationsOf } from './locations'
import type { Logs } from '../diagnostics/logs'
import { writeAppPreference } from '../preferences/preferences'
import { answerPictureSaves } from './savePicture'
import { isPlace, showPlace } from './storage'
import { checkPick, earlierWith, makeFolder, stateOf } from './taskFolders'

/*
 * Where Althar keeps its data (About › Storage, DEV-147): the profile, the
 * logs and new tasks' folders, each opened in the system's file manager; how
 * big each is, the runtime measures. The window names a place by its id,
 * never by its path. And where new tasks' folders go (DEV-145, taskFolders.ts):
 * ALTHAR_WORKTREES, else the folder chosen in Settings where it can be used
 * now, else where the platform keeps them. The Flatpak keeps them beside its
 * profile, the only place both sides of it share (ADR-027), and offers no
 * other. Read from the profile as Althar starts, before the runtime does; the
 * runtime is told each time it changes.
 */

/** Where new tasks' folders go, as Althar starts. */
export const taskFoldersAtStart = (locations: () => ReturnType<typeof locationsOf>) => {
  const sandboxed = process.env.FLATPAK_ID !== undefined
  const env = process.env.ALTHAR_WORKTREES === '' ? undefined : process.env.ALTHAR_WORKTREES
  const defaultTaskFolders = () => locationsOf({ ...process.env, ALTHAR_WORKTREES: '' }, process.platform, homedir()).worktrees
  const root = taskRoot(
    sandboxed ? locations().worktrees : (env ?? defaultTaskFolders()),
    sandboxed || env !== undefined ? null : chosenWorktrees(locations().profile),
    () => performance.now(),
  )
  return {
    /** In a Flatpak, which keeps them beside its profile. */
    sandboxed,
    /** ALTHAR_WORKTREES, where it is set. */
    env,
    root,
  }
}

export interface PlacesOptions {
  readonly profile: () => string
  readonly logs: Pick<Logs, 'dir' | 'info'>
  readonly taskFolders: ReturnType<typeof taskFoldersAtStart>
  readonly preferences: Pick<HeldPreferences, 'read' | 'now' | 'hold'>
  /** Tells the runtime the folder chosen for new tasks' folders. */
  readonly told: (chosen: string | null) => void
  /** Whether a window's workspace, by its web contents' id, is this computer's. */
  readonly onThisComputer: (id: number) => boolean
}

export const answerPlaces = ({
  profile,
  logs,
  taskFolders: { sandboxed, env, root },
  preferences,
  told,
  onThisComputer,
}: PlacesOptions) => {
  // About › Storage (DEV-147): where Althar keeps its data, and the system's file manager opened on one. How big each is, the runtime measures. The window names a place by id, never by path.
  const storagePlaces = () => ({ profile: profile(), logs: logs.dir, worktrees: root.root() })
  answer('althar:storage-places', () => storagePlaces())
  answer('althar:storage-show', async (_event, place: unknown) => {
    if (!isPlace(place)) throw new Error(`Althar keeps nothing in ${String(place)}.`)
    await showPlace(storagePlaces(), place, (path) => shell.openPath(path))
  })

  /*
   * Where new tasks' folders go (DEV-145): the state as it is now, read each time the window asks (as Settings opens and the window
   * comes back to the front), so a drive taken out or put back shows. Reading changes nothing: the runtime checks the chosen folder
   * itself as it makes each task's folder, and is told only when the person chooses another. Folders already made stay where they are.
   */
  const stateNow = async (): Promise<TaskFolders> => {
    await preferences.read
    return stateOf({
      chosen: root.chosen,
      env,
      fallback: root.fallback,
      earlier: preferences.now().taskFoldersEarlier,
      sandboxed,
      home: homedir(),
      platform: process.platform,
    })
  }

  /* One change of place at a time, in the order asked: each kept, then told to the runtime, before the next begins. A read waits for
   * the changes asked before it, so it never answers with a place already left. */
  let changing: Promise<unknown> = Promise.resolve()
  const taskFoldersNow = () => changing.then(stateNow)

  /** Keeps the person's choice, null for the default, with the place left among the earlier ones; then the state as it now stands. */
  const keepTaskFolders = (chosen: string | null) => {
    const kept = changing.then(async () => {
      await preferences.read
      const earlier = earlierWith(preferences.now().taskFoldersEarlier, root.root(), chosen ?? root.fallback)
      const keptEarlier = await writeAppPreference(profile(), 'taskFoldersEarlier', earlier)
      const keptChosen = await writeAppPreference(profile(), 'taskFolders', chosen)
      preferences.hold({ taskFolders: keptChosen, taskFoldersEarlier: keptEarlier })
      root.choose(keptChosen)
      told(keptChosen)
      logs.info('Task folders chosen', { chosen: keptChosen })
      return stateNow()
    })
    changing = kept.catch(() => undefined)
    return kept
  }

  answer('althar:task-folders', () => taskFoldersNow())

  // Another folder, from the system's picker: checked, made with Althar's mark, kept. A refusal says why in a line; a cancel is null.
  answerLocal(onThisComputer, 'althar:choose-task-folders', async (event) => {
    if (env !== undefined || sandboxed) return { refused: words.main.app.taskFolders.setOutside }
    const window = BrowserWindow.fromWebContents(event.sender)
    const options = {
      properties: ['openDirectory' as const, 'createDirectory' as const],
      title: words.main.app.taskFolders.title,
      message: words.main.app.taskFolders.message,
      buttonLabel: words.main.app.taskFolders.choose,
      defaultPath: dirname(root.root()),
    }
    const result = window === null ? await dialog.showOpenDialog(options) : await dialog.showOpenDialog(window, options)
    const picked = result.canceled ? undefined : result.filePaths[0]
    if (picked === undefined) return null
    await preferences.read
    const { taskFolders: chosen, taskFoldersEarlier } = preferences.now()
    const known = [root.fallback, root.root(), ...taskFoldersEarlier, ...(chosen === null ? [] : [chosen])]
    const checked = await checkPick(picked, { home: homedir(), profile: profile(), known, platform: process.platform })
    if ('refused' in checked) return checked
    await makeFolder(checked.folder)
    return keepTaskFolders(checked.folder)
  })

  // Back to where the platform keeps them.
  answer('althar:default-task-folders', () => keepTaskFolders(null))

  // Opens the folder in the system's file manager; fails with what the system said, as where a drive isn't connected.
  answer('althar:show-task-folders', async () => {
    const { folder } = await taskFoldersNow()
    const failed = await shell.openPath(folder)
    if (failed !== '') throw new Error(failed)
  })

  // A picture in a thread, saved on this computer, whatever workspace the window is on (savePicture.ts).
  answerPictureSaves()
}
