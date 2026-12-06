import { type DragEvent, useRef, useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import { IconButton, Menu, MenuItem } from '@althar/ui/primitives'

import { initialsOf, type Person } from './account'
import s from './parts.module.css'
import { words } from './words'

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

/**
 * The picture, large, at the head of the account's page: pressed, or with a picture dropped on it, it changes; the round
 * button at its edge changes or removes it. Hovered or focused, it says it can be changed.
 */
export function PictureEdit({
  person,
  size = 80,
  onPick,
}: {
  person: Person
  size?: number
  /** A picture chosen, as an object URL; null removes it. */
  onPick: (picture: string | null) => void
}) {
  const pick = usePicturePick(onPick)
  const [over, setOver] = useState(false)
  const take = (event: DragEvent) => {
    event.preventDefault()
    setOver(false)
    const file = event.dataTransfer.files[0]
    if (file !== undefined && file.type.startsWith('image/')) onPick(URL.createObjectURL(file))
  }
  return (
    <span className={s.pictureEdit} style={{ width: size, height: size }}>
      {pick.element}
      <button
        type="button"
        className={[s.picturePress, over && s.pictureOver].filter(Boolean).join(' ')}
        aria-label={person.picture === null ? words.addPicture : words.changePictureLabel}
        onClick={pick.pick}
        onDragOver={(event) => {
          event.preventDefault()
          setOver(true)
        }}
        onDragLeave={() => setOver(false)}
        onDrop={take}
      >
        <Avatar person={person} size={size} />
        <span className={s.pictureVeil} aria-hidden="true">
          <Icon name="image" size={16} />
          <span>{person.picture === null ? words.add : words.change}</span>
        </span>
      </button>
      {person.picture !== null && (
        <Menu
          label={words.picture}
          align="start"
          trigger={<IconButton icon="pencil" label={words.pictureMenu} size="small" className={s.pictureBadge} />}
        >
          <MenuItem icon="image" onSelect={pick.pick}>
            {words.choosePicture}
          </MenuItem>
          <MenuItem tone="danger" quiet onSelect={() => onPick(null)}>
            {words.removePicture}
          </MenuItem>
        </Menu>
      )}
    </span>
  )
}
