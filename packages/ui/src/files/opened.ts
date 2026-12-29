import { useCallback, useEffect, useRef, useState } from 'react'

import { troubleOf, type Trouble } from './readers'

/** A file on its way, or open, or why it isn't. One already open stays while a newer version of it opens. */
export interface Opened<T> {
  readonly value: T | null
  readonly trouble: Trouble | null
  /** How much of it has come, once that is worth saying. */
  readonly progress: { readonly read: number; readonly total: number } | null
  readonly retry: () => void
}

/**
 * Opens what `open` opens, again as `key` changes, and closes it as it goes. `close` gives back what one holds: an open
 * file has a worker of its own.
 */
export const useOpened = <T>(
  key: string,
  open: (signal: AbortSignal, onProgress: (read: number, total: number | null) => void) => Promise<T>,
  close: (value: T) => void,
): Opened<T> => {
  const [attempt, setAttempt] = useState(0)
  const [state, setState] = useState<Omit<Opened<T>, 'retry'>>({ value: null, trouble: null, progress: null })
  const held = useRef<T | null>(null)
  const work = useRef({ open, close })
  useEffect(() => {
    work.current = { open, close }
  })
  useEffect(() => {
    const stopped = new AbortController()
    let said = performance.now()
    work.current
      .open(stopped.signal, (read, total) => {
        // A quick one never says how far it is, and a slow one about ten times a second.
        if (stopped.signal.aborted || total === null || performance.now() - said < 100) return
        said = performance.now()
        setState((was) => ({ ...was, progress: { read, total } }))
      })
      .then(
        (value) => {
          if (stopped.signal.aborted) return work.current.close(value)
          const was = held.current
          held.current = value
          setState({ value, trouble: null, progress: null })
          if (was !== null) work.current.close(was)
        },
        (error: unknown) => {
          if (stopped.signal.aborted) return
          const was = held.current
          held.current = null
          setState({ value: null, trouble: troubleOf(error), progress: null })
          if (was !== null) work.current.close(was)
        },
      )
    return () => stopped.abort()
  }, [key, attempt])
  useEffect(
    () => () => {
      if (held.current !== null) work.current.close(held.current)
      held.current = null
    },
    [],
  )
  const retry = useCallback(() => {
    setState((was) => ({ ...was, trouble: null, progress: null }))
    setAttempt((was) => was + 1)
  }, [])
  return { ...state, retry }
}
