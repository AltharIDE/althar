import { Children, Fragment, isValidElement, type ReactNode } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { ProjectMark } from '../../foundations/ProjectMark/ProjectMark'
import type { ProjectRef } from '../../home/ProjectWord/ProjectWord'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Menu, MenuRadioGroup, MenuRadioItem } from '../../primitives/Menu/Menu'
import s from './PlacePick.module.css'

/*
 * Where what is asked goes, in the composer's lower row before who answers
 * it: no project, a chat on this computer, or one of the projects, where it
 * goes to the project's coordinator. A quiet button with the place's glyph,
 * its name and a chevron opens the places, one a row, each saying what
 * picking it does at the menu's foot while it is highlighted. On a home
 * that isn't the person's own computer there is no chat on no project, so
 * without `computer` there are only the projects.
 *
 * Pickers puts the composer's pickers side by side, a hairline between each:
 * where it goes, then who answers.
 */

export interface PlacePickText {
  /** What the button and its menu are: read before the place it names. */
  label: string
  /** No project: a chat on this computer. */
  none: string
  /** What no project means, on the computer it is named by. */
  noneNote: (computer: string) => string
  /** What picking a project means. */
  projectNote: string
}

export const placePickText: PlacePickText = {
  label: 'Where it goes',
  none: 'No project',
  noneNote: (computer) => `A chat on ${computer}`,
  projectNote: 'To its coordinator',
}

/** A project it can go to. */
export interface PlacePickProject {
  id: string
  project: ProjectRef
}

export interface PlacePickProps {
  /** A project's id, or null for no project. */
  value: string | null
  projects: readonly PlacePickProject[]
  /** This computer's name (This Mac), for a chat on no project. Without it there is no such place, and `value` is a project. */
  computer?: string
  onChange: (value: string | null) => void
  className?: string
  text?: Partial<PlacePickText>
}

/** The radio value of no project: one no project's id takes. */
const NONE = '\u0000none'

export function PlacePick({ value, projects, computer, onChange, className, text }: PlacePickProps) {
  const t = { ...placePickText, ...text }
  const chosen = value === null ? undefined : projects.find((one) => one.id === value)
  const none = computer !== undefined && chosen === undefined
  // With no place it can name (no computer, and no project given), it asks where.
  const name = chosen?.project.name ?? (none ? t.none : t.label)
  return (
    <Menu
      label={t.label}
      placement="below"
      align="start"
      width={288}
      descriptions="foot"
      trigger={
        <button type="button" className={cx(s.button, className)} aria-label={name === t.label ? name : `${t.label}: ${name}`}>
          {chosen !== undefined ? (
            <ProjectMark seed={chosen.project.seed} ink={chosen.project.ink} size={14} className={s.glyph} />
          ) : (
            none && <Icon name="computer" size={14} className={s.glyph} />
          )}
          <span className={s.name}>{name}</span>
          <Icon name="chevronD" size={10} className={s.chevron} />
        </button>
      }
    >
      <MenuRadioGroup label={t.label} value={chosen?.id ?? NONE} onChange={(picked) => onChange(picked === NONE ? null : picked)}>
        {computer !== undefined && (
          <MenuRadioItem value={NONE} lead={<Icon name="computer" size={16} />} description={t.noneNote(computer)}>
            {t.none}
          </MenuRadioItem>
        )}
        {projects.map(({ id, project }) => (
          <MenuRadioItem
            key={id}
            value={id}
            lead={<ProjectMark seed={project.seed} ink={project.ink} size={16} />}
            description={t.projectNote}
          >
            {project.name}
          </MenuRadioItem>
        ))}
      </MenuRadioGroup>
    </Menu>
  )
}

export type PickersProps = RootProps<'div', { children: ReactNode }>

/** The composer's pickers side by side, a hairline between each: for its `picker` slot. */
export function Pickers({ children, className, ...rest }: PickersProps) {
  const pickers = Children.toArray(children).filter(isValidElement)
  return (
    <div className={cx(s.pickers, className)} {...rest}>
      {pickers.map((picker, i) => (
        <Fragment key={picker.key ?? i}>
          {i > 0 && <span className={s.rule} aria-hidden="true" />}
          {picker}
        </Fragment>
      ))}
    </div>
  )
}
