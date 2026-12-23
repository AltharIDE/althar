import { useRef } from 'react'

import { ActionButton } from '../../primitives/ActionButton/ActionButton'
import { Menu, MenuItem, MenuRadioGroup, MenuRadioItem } from '../../primitives/Menu/Menu'
import type { AutomationChoice } from './AutomationCard'
import s from './AutomationCard.module.css'

/** One of a few words, from a menu drawn as the plan card's pickers are; without a way to change it, the words alone. */
export function Pick({
  label,
  value,
  shown,
  options,
  onChange,
  others = [],
}: {
  label: string
  value: string
  /** What the button says, where that isn't the choice it is on. */
  shown?: string
  options: readonly AutomationChoice[]
  onChange?: (value: string) => void
  /** Last items that each open something of their own. */
  others?: readonly { readonly label: string; readonly onOpen: () => void }[]
}) {
  const said = shown ?? options.find((option) => option.value === value)?.label ?? value
  // Picking "Another time…" or "Monthly…", or a choice that asks for more, takes focus on to what it opens, not back to the button.
  const away = useRef(false)
  if (onChange === undefined) return <span className={s.plain}>{said}</span>
  return (
    <Menu
      label={label}
      width={260}
      returnFocus={() => {
        const back = !away.current
        away.current = false
        return back
      }}
      trigger={
        <ActionButton className={s.pick} trailingIcon="chevronD">
          {said}
        </ActionButton>
      }
    >
      <MenuRadioGroup
        label={label}
        value={value}
        onChange={(picked) => {
          away.current = options.find((option) => option.value === picked)?.asks !== undefined
          onChange(picked)
        }}
      >
        {options.map((option) => (
          <MenuRadioItem key={option.value} value={option.value} {...(option.hint === undefined ? {} : { hint: option.hint })}>
            {option.label}
          </MenuRadioItem>
        ))}
        {others.map((other) => (
          <MenuItem
            key={other.label}
            onSelect={() => {
              away.current = true
              other.onOpen()
            }}
          >
            {other.label}
          </MenuItem>
        ))}
      </MenuRadioGroup>
    </Menu>
  )
}
