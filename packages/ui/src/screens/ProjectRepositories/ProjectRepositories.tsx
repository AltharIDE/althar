import type { ReactNode } from 'react'

import { Afterimage } from '../../lib/motion/Afterimage'
import { cx } from '../../lib/dom/cx'
import { useDragOver } from '../../lib/dom/dragOver'
import type { RootProps } from '../../lib/dom/props'
import { Button } from '../../primitives/Button/Button'
import { Disclosure, Fold } from '../../primitives/Fold/Fold'
import type { HeadingLevel } from '../../primitives/Heading/Heading'
import { Problem } from '../../primitives/Problem/Problem'
import { SettingGroup } from '../../setup/Preferences/Preferences'
import { RepositoryMap, type RepositoryMapProps } from '../../setup/RepositoryMap/RepositoryMap'
import { SettingNote } from '../../setup/SettingParts/SettingNote'
import s from './ProjectRepositories.module.css'

/*
 * A project's repositories, in its settings: what its tasks may change, and where their work goes. The folders on
 * this computer as modules fanning into the code hosts their work goes to, each opening the repository's own page,
 * under a heading with the ways to add one: a folder picked, or dropped anywhere on them, or a repository cloned. The
 * screen gives what chooses one to clone (`cloning`), which opens under the map as everything opens, and folds away
 * as it is cloned or put away. With none, and none being read, one line says how one gets here.
 */

/** How long a picture of what chose one stays after it is put away, for it to fold away rather than vanish: the kit's --fold, and a little. */
const FOLDED = 400

export interface ProjectRepositoriesText {
  title: string
  /** While a folder is held over them. */
  dropping: string
  add: string
  clone: string
  /** With none: how one gets here. */
  none: string
  /** With none, where one can be cloned too. */
  noneClone: string
}

export const projectRepositoriesText: ProjectRepositoriesText = {
  title: 'Repositories',
  dropping: 'Let go to add it',
  add: 'Add a folder',
  clone: 'Clone',
  none: 'None yet: add the folder its code is in, or drop it here',
  noneClone: 'None yet: clone its repository, or add the folder its code is in',
}

export type ProjectRepositoriesProps = RootProps<
  'section',
  Pick<RepositoryMapProps, 'repositories' | 'hosts' | 'reading' | 'onOpen' | 'onConnect' | 'focused'> & {
    /** What they are, under the heading's ⓘ. */
    note?: ReactNode
    /** Opens the system's folder picker. Without it, nothing is added here. */
    onAdd?: () => void
    /** Folders dropped on them. Without it, a drop does nothing. */
    onDrop?: (files: readonly File[]) => void
    /** Starts cloning one: the screen shows what chooses it in `cloning`. Without it, nothing is cloned here. */
    onClone?: () => void
    /** What chooses a repository to clone and where it goes, under the map, while one is being chosen. */
    cloning?: ReactNode
    /** A folder is being added. */
    adding?: boolean
    /** Why the last change didn't happen. */
    error?: string
    headingLevel?: HeadingLevel
    text?: Partial<ProjectRepositoriesText>
    mapText?: RepositoryMapProps['text']
  }
>

export function ProjectRepositories({
  note,
  onAdd,
  onDrop,
  onClone,
  cloning,
  adding = false,
  error,
  headingLevel = 2,
  text,
  mapText,
  repositories,
  hosts,
  reading,
  onOpen,
  onConnect,
  focused,
  className,
  ...rest
}: ProjectRepositoriesProps) {
  const t = { ...projectRepositoriesText, ...text }
  const { over, handlers } = useDragOver(onDrop)
  const open = cloning != null
  return (
    <SettingGroup
      title={t.title}
      {...(note === undefined ? {} : { note })}
      headingLevel={headingLevel}
      {...(onAdd === undefined && onClone === undefined
        ? {}
        : {
            action: (
              <>
                {onDrop !== undefined && (
                  <span className={s.drop} aria-live="polite">
                    {over ? t.dropping : ''}
                  </span>
                )}
                {onAdd !== undefined && (
                  <Button variant="quiet" size="small" icon="plus" busy={adding} onClick={onAdd}>
                    {t.add}
                  </Button>
                )}
                {onClone !== undefined && (
                  <Button variant="quiet" size="small" icon="download" onClick={onClone} aria-expanded={open}>
                    {t.clone}
                  </Button>
                )}
              </>
            ),
          })}
      className={cx(s.repositories, over && s.over, className)}
      {...handlers}
      {...rest}
    >
      {error !== undefined && <Problem>{error}</Problem>}
      <div className={s.body}>
        {repositories.length === 0 && (reading === undefined || reading.length === 0) ? (
          <SettingNote>{onClone === undefined ? t.none : t.noneClone}</SettingNote>
        ) : (
          <RepositoryMap
            repositories={repositories}
            hosts={hosts}
            {...(reading === undefined ? {} : { reading })}
            {...(onOpen === undefined ? {} : { onOpen })}
            {...(onConnect === undefined ? {} : { onConnect })}
            {...(focused === undefined ? {} : { focused })}
            {...(mapText === undefined ? {} : { text: mapText })}
          />
        )}
        {/* Always there where one can be cloned, so it opens as everything does, rather than appearing. */}
        {onClone !== undefined && (
          <Disclosure open={open}>
            {/* Bled, so the outer borders of what is in it aren't cut off at its sides. */}
            <Fold>
              {/* Put away, it stops at once; what folds away is only a picture of it. */}
              <Afterimage open={open} lasts={FOLDED}>
                <div className={s.cloning}>{cloning}</div>
              </Afterimage>
            </Fold>
          </Disclosure>
        )}
      </div>
    </SettingGroup>
  )
}
