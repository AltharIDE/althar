import { useCallback, useEffect, useRef, useState } from 'react'

import { words } from '@althar/words'

import type { TaskFolders } from '../../../../main/preferences/appPreferences'
import { useServices } from '../../../data/Services'

/*
 * Where new tasks' folders go (DEV-145), as Settings › Work on this computer
 * shows it: read as the page opens and again each time the window comes back
 * to the front, so a drive taken out or put back shows. Going back to the
 * default shows at once and is undone, with a line, where main couldn't keep
 * it; another folder comes from the system's picker, its answer when the
 * person picks. A read that began before a change, or ends while one is
 * under way, is dropped, so it never puts the old place back; of changes,
 * the last one asked for counts. Null where this window can't choose it.
 */

/** What main threw, without Electron's wrapping. */
const thrown = (error: unknown) =>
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
  // Changes asked for, and those still under way: a read counts only where none was asked since it began, and none is under way;
  // a change's answer counts only where it is the last one asked for.
  const changes = useRef(0)
  const pending = useRef(0)
  const reads = useRef(0)
  const latest = <A>(answer: Promise<A>, then: (value: A) => void, failed: (error: unknown) => void) => {
    const mine = ++changes.current
    pending.current += 1
    answer
      .then(
        (value) => mine === changes.current && then(value),
        (error: unknown) => mine === changes.current && failed(error),
      )
      .finally(() => (pending.current -= 1))
  }

  const read = useCallback(() => {
    if (folders === undefined) return
    const mine = ++reads.current
    const since = changes.current
    const current = () => mine === reads.current && since === changes.current && pending.current === 0
    folders.read().then(
      (value) => current() && setState(value),
      (failed: unknown) => current() && setError(thrown(failed)),
    )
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
    // oxlint-disable-next-line althar/press-at-once -- The system's folder picker is what the press shows, at once.
    choose: () => {
      setError(null)
      latest(
        folders.choose(),
        (answer) => {
          if (answer === null) return
          if ('refused' in answer) setError(answer.refused)
          else setState(answer)
        },
        (failed) => setError(thrown(failed)),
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
      latest(folders.useDefault(), setState, (failed) => {
        setState(before)
        setError(words.app.settings.taskFolderPlace.notBack(before.defaultFolder, thrown(failed)))
      })
    },
    show: () => {
      setError(null)
      folders.show().catch((failed: unknown) => setError(thrown(failed)))
    },
  }
}
