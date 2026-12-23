import type { ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import { Icon } from '../../foundations/Icon/Icon'
import { HoverCard } from '../../primitives/HoverCard/HoverCard'
import s from './SettingParts.module.css'

/*
 * What a page, a section or a setting says beyond its name: behind an ⓘ beside it, on hover or focus. A page never
 * has a lede and a section never a line under its name; a row has at most one short line under it, and the rest
 * goes here.
 */

export type SettingInfoText = Words['kit']['setup']['settingInfo']

export const settingInfoText: SettingInfoText = words.kit.setup.settingInfo

export interface SettingInfoProps {
  children: ReactNode
  text?: Partial<SettingInfoText>
}

/** An ⓘ beside a name, which says the rest. */
export function SettingInfo({ children, text }: SettingInfoProps) {
  const t = { ...settingInfoText, ...text }
  return (
    <HoverCard card={children} placement="above" align="start" width={300}>
      <button type="button" className={s.info} aria-label={t.label}>
        <Icon name="info" size={13} />
      </button>
    </HoverCard>
  )
}

/**
 * A note cut for a row: its first sentence, where that is short, as the line under the name, and the rest for the ⓘ;
 * a long first sentence goes whole under the ⓘ. What isn't plain text is kept as the line.
 */
export const cutNote = (note: ReactNode, short = 80): { readonly line: ReactNode; readonly more: ReactNode } => {
  if (typeof note !== 'string') return { line: note, more: null }
  const found = /^(.+?[.!?])\s+(\S.*)$/su.exec(note)
  const first = found?.[1] ?? note
  const rest = found?.[2] ?? null
  if (first.length > short) return { line: null, more: note }
  return { line: first, more: rest }
}
