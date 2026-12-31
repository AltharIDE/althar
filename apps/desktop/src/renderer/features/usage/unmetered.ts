import { useState } from 'react'

/* Whether the peek shows the agents nothing reads the usage of: hidden until asked for, and this window's own, kept across launches. */

const KEY = 'althar.usage.unmetered'

const stored = (): boolean => {
  try {
    return window.localStorage.getItem(KEY) === 'shown'
  } catch {
    return false
  }
}

export const useShowUnmetered = (): readonly [boolean, (show: boolean) => void] => {
  const [show, setShow] = useState(stored)
  return [
    show,
    (next) => {
      setShow(next)
      try {
        window.localStorage.setItem(KEY, next ? 'shown' : 'hidden')
      } catch {
        // Not kept across launches; it still holds for this window.
      }
    },
  ]
}
