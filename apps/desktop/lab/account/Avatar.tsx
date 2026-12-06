import { useRef } from 'react'

import { initialsOf, type Person } from './account'
import s from './parts.module.css'

/* ---- the picture ---------------------------------------------------------------- */

/** The person's picture, round; their initials on the page's warm fill until they add one. */
export function Avatar({ person, size = 32, className }: { person: Person; size?: number; className?: string }) {
  const style = { width: size, height: size, fontSize: Math.round(size * 0.38) }
  return person.picture === null ? (
    <span className={[s.avatar, className].filter(Boolean).join(' ')} style={style} aria-hidden="true">
      {initialsOf(person.name)}
    </span>
  ) : (
    <img className={[s.avatar, className].filter(Boolean).join(' ')} style={style} src={person.picture} alt="" />
  )
}

/** A picture from a file, as the system's own chooser gives it. */
export function usePicturePick(onPick: (url: string) => void) {
  const input = useRef<HTMLInputElement>(null)
  const element = (
    <input
      ref={input}
      type="file"
      accept="image/png,image/jpeg,image/webp,image/gif"
      hidden
      onChange={(event) => {
        const file = event.target.files?.[0]
        if (file !== undefined) onPick(URL.createObjectURL(file))
        event.target.value = ''
      }}
    />
  )
  return { element, pick: () => input.current?.click() }
}
