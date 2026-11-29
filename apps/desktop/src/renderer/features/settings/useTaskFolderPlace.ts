import { useCallback, useEffect, useState } from 'react'

import type { TaskFolders } from '../../../main/appPreferences'
import { useServices } from '../../data/services'

/*
 * Where new tasks' folders go (DEV-145), as Settings › Work on this computer
 * shows it: read as the page opens and again each time the window comes back
 * to the front, so a drive taken out or put back shows. Going back to the
 * default shows at once and is undone, with a line, where main couldn't keep
 * it; another folder comes from the system's picker, its answer when the
 * person picks. Null where this window can't choose it.
 */

/** What main threw, without Electron's wrapping. */
const words = (error: unknown) =>
  (error instanceof Error ? error.message : String(error)).replace(/^Error invoking remote method '[^']*': (Error: )?/, '')

export interface TaskFolderPlaceModel {
  readonly state: TaskFolders | null
  readonly error: string | null
  readonly choose: () => void
  readonly useDefault: () => void
  readonly show: () => void
}

export const useTaskFolderPlace = (): TaskFolderPlaceModel | null => {
  const { host } = useServices()
  const folders = host.taskFolders
  const [state, setState] = useState<TaskFolders | null>(null)
  const [error, setError] = useState<string | null>(null)

  const read = useCallback(() => {
    folders?.read().then(setState, (failed: unknown) => setError(words(failed)))
  }, [folders])

  useEffect(() => {
    read()
    window.addEventListener('focus', read)
    return () => window.removeEventListener('focus', read)
  }, [read])

  if (folders === undefined) return null
  return {
    state,
    error,
    choose: () => {
      setError(null)
      folders.choose().then(
        (answer) => {
          if (answer === null) return
          if ('refused' in answer) setError(answer.refused)
          else setState(answer)
        },
        (failed: unknown) => setError(words(failed)),
      )
    },
    useDefault: () => {
      if (state === null) return
      const before = state
      setError(null)
      // Shown at once: the default, from the platform, with nothing wrong.
      setState({
        ...state,
        folder: state.defaultFolder,
        shown: state.defaultFolder,
        crumbs: state.defaultCrumbs,
        inUse: state.defaultFolder,
        from: 'default',
        problem: null,
        disk: state.problem === null && state.from === 'default' ? state.disk : null,
      })
      folders.useDefault().then(setState, (failed: unknown) => {
        setState(before)
        setError(`Couldn’t go back to ${before.defaultFolder}: ${words(failed)}`)
      })
    },
    show: () => {
      setError(null)
      folders.show().catch((failed: unknown) => setError(words(failed)))
    },
  }
}
