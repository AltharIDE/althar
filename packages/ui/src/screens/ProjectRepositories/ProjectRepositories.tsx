import type { ReactNode } from 'react'

import { Afterimage } from '../../lib/motion/Afterimage'
import { cx } from '../../lib/dom/cx'
import { useDragOver } from '../../lib/dom/dragOver'
import type { RootProps } from '../../lib/dom/props'
import { Button } from '../../primitives/Button/Button'
import { Disclosure, Fold } from '../../primitives/Fold/Fold'
import { below, type HeadingLevel } from '../../primitives/Heading/Heading'
import { Problem } from '../../primitives/Problem/Problem'
import { EmptyState } from '../../setup/EmptyState/EmptyState'
import { SettingGroup } from '../../setup/Preferences/Preferences'
import { RepositoryMap, type RepositoryMapProps } from '../../setup/RepositoryMap/RepositoryMap'
import s from './ProjectRepositories.module.css'

/*
 * A project's repositories, in its settings: what its tasks may change, and
 * where their work goes. The folders on this computer and the code hosts
 * their remotes are on, wired together, under a heading with the way to add
 * a folder; one is picked, or dropped anywhere on them. One left out stays
 * with the tasks made with it, and nothing in its folder changes; the last
 * one stays, as tasks need somewhere to work. Each change is kept at once.
 * With none, and none being read, what will be here and how one gets here
 * stand in the map's place, under the way to add one. Beside adding a
 * folder, one can be cloned: the screen gives what chooses it (`cloning`),
 * which opens above the map as everything opens, and folds away as it is
 * cloned or put away.
 */

/** How long a picture of what chose one stays after it is put away, for it to fold away rather than vanish: the kit's --fold, and a little. */
const FOLDED = 400

export interface ProjectRepositoriesText {
  title: string
  /** What they are, under the heading, where the page around them doesn't say. */
  note?: string
  drop: string
  /** While a folder is held over them. */
  dropping: string
  add: string
  clone: string
  leaveOut: (project: string) => string
  /** With none: what will be here, and how one gets here. */
  none: string
  noneLine: string
  /** With none, where one can be cloned too. */
  noneLineClone: string
}

export const projectRepositoriesText: ProjectRepositoriesText = {
  title: 'Repositories',
  drop: 'or drop a folder here',
  dropping: 'Let go to add it',
  add: 'Add a folder',
  clone: 'Clone a repository',
  leaveOut: (project) => `Leave out of ${project}`,
  none: 'No repositories yet',
  noneLine: 'Add the folder its code is in, and its tasks work there.',
  noneLineClone: 'Clone its repository, or add the folder its code is in, and its tasks work there.',
}

export type ProjectRepositoriesProps = RootProps<
  'section',
  Pick<
    RepositoryMapProps,
    | 'repositories'
    | 'hosts'
    | 'reading'
    | 'worktrees'
    | 'onTowardChange'
    | 'onTowardCreate'
    | 'onTargetChange'
    | 'onAddRemote'
    | 'onLeaveOut'
    | 'onOpen'
    | 'onConnect'
    | 'putOnHost'
  > & {
    project: string
    /** Opens the system's folder picker. Without it, nothing is added here. */
    onAdd?: () => void
    /** Folders dropped on them. Without it, a drop does nothing. */
    onDrop?: (files: readonly File[]) => void
    /** Starts cloning one: the screen shows what chooses it in `cloning`. Without it, nothing is cloned here. */
    onClone?: () => void
    /** What chooses a repository to clone and where it goes, over the map, while one is being chosen. */
    cloning?: ReactNode
    /** A folder is being added. */
    adding?: boolean
    /** Why the last change didn't happen. */
    error?: string
    /** The heading's rank; the map's columns are one below. */
    headingLevel?: HeadingLevel
    text?: Partial<ProjectRepositoriesText>
    mapText?: RepositoryMapProps['text']
  }
>

export function ProjectRepositories({
  project,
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
  worktrees,
  onTowardChange,
  onTowardCreate,
  onTargetChange,
  onAddRemote,
  onLeaveOut,
  onOpen,
  onConnect,
  putOnHost,
  className,
  ...rest
}: ProjectRepositoriesProps) {
  const t = { ...projectRepositoriesText, ...text }
  const { over, handlers } = useDragOver(onDrop)
  const open = cloning != null
  return (
    <SettingGroup
      title={t.title}
      {...(t.note === undefined ? {} : { note: t.note })}
      headingLevel={headingLevel}
      {...(onAdd === undefined && onClone === undefined
        ? {}
        : {
            action: (
              <span className={s.add}>
                {onDrop !== undefined && onAdd !== undefined && (
                  <span className={s.drop} aria-live="polite">
                    {over ? t.dropping : t.drop}
                  </span>
                )}
                {onAdd !== undefined && (
                  <Button size="small" icon="plus" busy={adding} onClick={onAdd}>
                    {t.add}
                  </Button>
                )}
                {onClone !== undefined && (
                  <Button size="small" icon="download" onClick={onClone} aria-expanded={cloning != null}>
                    {t.clone}
                  </Button>
                )}
              </span>
            ),
          })}
      className={cx(s.repositories, over && s.over, className)}
      {...handlers}
      {...rest}
    >
      {error !== undefined && <Problem>{error}</Problem>}
      <div className={s.body}>
        {/* Always there where one can be cloned, so it opens as everything does, rather than appearing. */}
        {onClone !== undefined && (
          <Disclosure open={open}>
            {/* Bled, so the outer borders of what is in it aren't cut off at its sides. */}
            <Fold>
              {/* Put away, it stops at once; what folds away is only a picture of it. */}
              <Afterimage open={open} lasts={FOLDED}>
                {cloning}
              </Afterimage>
            </Fold>
          </Disclosure>
        )}
        {repositories.length === 0 && (reading === undefined || reading.length === 0) ? (
          <EmptyState
            icon="folder"
            title={t.none}
            line={onClone === undefined ? t.noneLine : t.noneLineClone}
            headingLevel={below(headingLevel)}
          />
        ) : (
          <RepositoryMap
            repositories={repositories}
            hosts={hosts}
            {...(onTowardChange === undefined ? {} : { onTowardChange })}
            {...(onTowardCreate === undefined ? {} : { onTowardCreate })}
            onTargetChange={onTargetChange}
            headingLevel={below(headingLevel)}
            text={{ leaveOut: t.leaveOut(project), ...mapText }}
            className={s.map}
            {...(reading === undefined ? {} : { reading })}
            {...(worktrees === undefined ? {} : { worktrees })}
            {...(onAddRemote === undefined ? {} : { onAddRemote })}
            {...(onLeaveOut === undefined ? {} : { onLeaveOut })}
            {...(onOpen === undefined ? {} : { onOpen })}
            {...(onConnect === undefined ? {} : { onConnect })}
            {...(putOnHost === undefined ? {} : { putOnHost })}
          />
        )}
      </div>
    </SettingGroup>
  )
}
