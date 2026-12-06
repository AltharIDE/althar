import { type DragEvent, useRef, useState } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Menu, MenuItem } from '../../primitives/Menu/Menu'
import { PersonPicture } from './PersonPicture'
import s from './YourAccount.module.css'
import { type YourAccountText, yourAccountText } from './yourAccountText'

/** The pictures the cloud takes: what the system's chooser offers, and what a drop may be. */
export const PICTURE_TYPES = ['image/png', 'image/jpeg', 'image/webp'] as const

export interface PictureEditProps {
  name: string
  picture?: string | undefined
  size?: number
  /** A picture chosen, or dropped on it. */
  onChoose: (file: File) => void
  onRemove: () => void
  text?: Partial<YourAccountText>
}

/**
 * The person's picture, large, to change: pressed, the system's chooser; a picture dropped on it, that one. Hovered,
 * focused or with one held over it, it says it can be. With a picture, the round button at its edge changes or removes it.
 */
export function PictureEdit({ name, picture, size = 80, onChoose, onRemove, text }: PictureEditProps) {
  const t = { ...yourAccountText, ...text }
  const input = useRef<HTMLInputElement>(null)
  const [over, setOver] = useState(false)
  const choose = () => input.current?.click()
  const take = (event: DragEvent) => {
    event.preventDefault()
    setOver(false)
    const file = event.dataTransfer.files[0]
    if (file !== undefined) onChoose(file)
  }
  return (
    <span className={s.pictureEdit} style={{ width: size, height: size }}>
      <input
        ref={input}
        type="file"
        accept={PICTURE_TYPES.join(',')}
        hidden
        onChange={(event) => {
          const file = event.target.files?.[0]
          if (file !== undefined) onChoose(file)
          event.target.value = ''
        }}
      />
      <button
        type="button"
        className={cx(s.picturePress, over && s.pictureOver)}
        aria-label={picture === undefined ? t.addPicture : t.changePicture}
        onClick={choose}
        onDragOver={(event) => {
          event.preventDefault()
          setOver(true)
        }}
        onDragLeave={() => setOver(false)}
        onDrop={take}
      >
        <PersonPicture name={name} picture={picture} size={size} />
        <span className={s.pictureVeil} aria-hidden="true">
          <Icon name="image" size={16} />
          <span>{picture === undefined ? t.add : t.change}</span>
        </span>
      </button>
      {picture !== undefined && (
        <Menu
          label={t.pictureMenu}
          align="start"
          trigger={<IconButton icon="pencil" label={t.pictureMenu} size="small" className={s.pictureBadge} />}
        >
          <MenuItem icon="image" onSelect={choose}>
            {t.choosePicture}
          </MenuItem>
          <MenuItem tone="danger" quiet onSelect={onRemove}>
            {t.removePicture}
          </MenuItem>
        </Menu>
      )}
    </span>
  )
}
