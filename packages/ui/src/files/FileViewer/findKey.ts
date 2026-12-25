import { type RefObject, useEffect } from 'react'

import { primaryDown } from '../../foundations/keys'

/**
 * Hears the system's find key where the person is in the file or in what holds it: a panel takes the focus as it
 * opens, before anything inside it does.
 */
export const useFindKey = (inside: RefObject<HTMLElement | null>, onFind: () => void) => {
  useEffect(() => {
    const heard = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() !== 'f' || !primaryDown(event) || event.shiftKey || event.altKey || event.defaultPrevented) return
      const box = inside.current
      const at = event.target
      if (box === null || !(at instanceof Element) || at === document.body) return
      const viewer = box.closest('[data-file-viewer]') ?? box
      if (!viewer.contains(at) && !(at.contains(viewer) && at !== document.documentElement)) return
      event.preventDefault()
      onFind()
    }
    document.addEventListener('keydown', heard)
    return () => document.removeEventListener('keydown', heard)
  }, [inside, onFind])
}
