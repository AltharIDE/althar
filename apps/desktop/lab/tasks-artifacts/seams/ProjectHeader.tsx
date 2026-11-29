import type { ReactNode } from 'react'

import type { Brand } from '../../../../../packages/ui/src/foundations/brands/brands'
import { BrandMark } from '../../../../../packages/ui/src/foundations/Marks/Marks'
import type { ProjectInk } from '../../../../../packages/ui/src/foundations/ProjectMark/drawing'
import { ProjectMark } from '../../../../../packages/ui/src/foundations/ProjectMark/ProjectMark'
import { Room, TaskStatus } from '../../../../../packages/ui/src/foundations/vocabulary'
import { cx } from '../../../../../packages/ui/src/lib/cx'
import { Heading, type HeadingLevel } from '../../../../../packages/ui/src/primitives/Heading/Heading'
import { Menu, MenuGroup, MenuItem } from '../../../../../packages/ui/src/primitives/Menu/Menu'
import { ChromeButton } from '../../../../../packages/ui/src/chrome/ChromeButton/ChromeButton'
import { PaneLayoutGroup, type PaneLayoutProps } from '../../../../../packages/ui/src/chrome/PaneLayout/PaneLayout'
import { roomFace, type RoomSwitchText } from '../../../../../packages/ui/src/chrome/RoomSwitch/RoomSwitch'
import { TaskHeader } from '../../../../../packages/ui/src/chrome/TaskHeader/TaskHeader'
import { TitleBar, type TitleBarProps } from '../../../../../packages/ui/src/chrome/TitleBar/TitleBar'
import { type WorkNeed, WorkStatus, workStatusText } from '../../../../../packages/ui/src/chrome/WorkStatus/WorkStatus'
import s from '../../../../../packages/ui/src/chrome/ProjectHeader/ProjectHeader.module.css'

import { unseenOf } from '../data'
import { useLab } from '../state'
import { labRoomOptions } from './rooms'

/*
 * The lab's copy of the kit's ProjectHeader, its views as the bar's direction
 * lays them (rooms.ts), with the Artifacts dot; in C, Automations in ⋯.
 *
 * The top of a project's screen, under the window's bar: the bar a task has,
 * so nothing at the top moves between a project and its tasks. Where a task
 * has its way back and its title, the project has its mark and its name, the
 * screen's heading. Then, as a task's: where it stands in one chip, its
 * views as its faces, and what it opens at the end.
 *
 * Where it stands is violet while something waits on you, its count a way
 * into the first of it (pointed at, what each is); blue while work runs, how
 * much; grey and checked when neither. Until the work is read, no chip.
 *
 * Its views are its home, its automations, its artifacts and its settings, a
 * violet dot on automations and settings where one paused itself or a
 * connection waits on you. The window's bar keeps only the tabs.
 *
 * At the end, what it runs (a RunButton), then ⋯: the home's layout (PaneLayout:
 * the conversation, the board, and their sides), then what it is made of: its
 * repositories, each with its host's mark, and the tracker its tasks name,
 * each opening where it lives. The project's colour is in its mark alone.
 */

export interface ProjectHeaderText {
  /** The views, for their landmark. */
  views: string
  /** Nothing waits and nothing runs. */
  quiet: string
  /** ⋯, its button and its menu. */
  more: string
  /** What the project is made of, as ⋯ heads it. */
  madeOf: string
  /** The views' own names and dots' words (RoomSwitch). */
  rooms?: Partial<RoomSwitchText>
}

export const projectHeaderText: ProjectHeaderText = {
  views: 'View',
  quiet: 'Nothing running',
  more: 'More',
  madeOf: 'Made of',
}

/** Something the project is made of: a repository with its host's mark, or the tracker its tasks name. */
export interface ProjectPart {
  id: string
  name: string
  /** Its host's or tracker's mark; without one, an empty place where it would be. */
  brand?: Brand
  /** Opens it where it lives (its repository on its host, its tracker's space); without it, it is listed, not offered. */
  onOpen?: () => void
  /** What opening it says: Open on GitHub. */
  openLabel?: string
}

export interface ProjectHeaderProps {
  name: string
  /** What its mark is drawn from: what stays when it is renamed, such as its id. */
  seed: string
  ink: ProjectInk
  /** How many things wait on you; with this and inProgress both unknown (the work not read yet), no chip. */
  yours?: number
  /** What waits on you, shown while the count is pointed at, each opening its own. */
  needs?: ReadonlyArray<WorkNeed>
  /** Opens the first thing that waits on you; without it, the count is words. */
  onYours?: () => void
  /** How many tasks are at work. */
  inProgress?: number
  /** The view it is on; the conversation or the board alone is the home. */
  room: Room
  onRoom: (room: Room) => void
  /** The conversation has something you haven't seen. */
  news?: boolean
  /** Something in its settings waits on you, such as a connection to sign in again. */
  settingsNeedYou?: boolean
  /** One of its automations paused itself, and says why. */
  automationsNeedYou?: boolean
  /** What the project is made of, its repositories first; with none, no ⋯. */
  parts?: ReadonlyArray<ProjectPart>
  /** The home's panes, which show and which side each is on, laid out from ⋯; without it, ⋯ has no layout. */
  panes?: PaneLayoutProps
  /** What it runs, with no agent: a RunButton. */
  run?: ReactNode
  /** Under the tabs, none; a window of its own leaves room for the system's lights. */
  lights?: TitleBarProps['lights']
  headingLevel?: HeadingLevel
  className?: string
  text?: Partial<ProjectHeaderText>
}

export function ProjectHeader({
  name,
  seed,
  ink,
  yours,
  needs,
  onYours,
  inProgress,
  room,
  onRoom,
  news,
  settingsNeedYou,
  automationsNeedYou,
  parts = [],
  panes,
  run,
  lights = 'none',
  headingLevel = 1,
  className,
  text,
}: ProjectHeaderProps) {
  const t = { ...projectHeaderText, ...text }
  const { status, state } = standingOf({ yours, needs, onYours, inProgress }, t)
  const lab = useLab()
  const unseen = unseenOf(lab)
  const artifacts = unseen.fresh.size > 0 ? 'fresh' : unseen.drawing.size > 0 ? 'drawing' : null
  // X shows what finished only; Y and Z, what still draws too.
  // On Artifacts itself the cards say it: the switch's dot is for while you are elsewhere, as the conversation's news is.
  const dot = room === Room.Artifacts || (lab.mark === 'x' && artifacts === 'drawing') ? null : artifacts
  const automationsInMore = lab.control === 'c'
  return (
    <div style={{ display: 'contents' }} data-lab-mark={lab.mark} data-lab-artifacts={dot ?? undefined}>
      <TitleBar
        lights={lights}
        className={cx(s.bar, className)}
        end={
          <TaskHeader
            title={name}
            status={status}
            {...(state === null ? {} : { state })}
            faces={labRoomOptions(lab.control, lab.name, {
              news: news === true,
              settingsNeedYou: settingsNeedYou === true,
              automationsNeedYou: automationsNeedYou === true,
              artifacts: dot,
            })}
            face={roomFace(room)}
            onFace={onRoom}
            text={{ faces: t.views }}
            actions={
              (panes !== undefined || run != null || parts.length > 0) && (
                <>
                  {run}
                  <More
                    parts={parts}
                    panes={panes}
                    label={t.more}
                    madeOf={t.madeOf}
                    {...(automationsInMore
                      ? {
                          automations: {
                            on: room === Room.Automations,
                            needsYou: automationsNeedYou === true,
                            onOpen: () => onRoom(Room.Automations),
                          },
                        }
                      : {})}
                  />
                </>
              )
            }
          />
        }
      >
        <Heading level={headingLevel} className={s.crumb} title={name}>
          <button type="button" className={s.home} onClick={() => onRoom(Room.Board)}>
            <ProjectMark seed={seed} ink={ink} size={18} className={s.mark} data-ink={ink} />
            <span className={s.name}>{name}</span>
          </button>
        </Heading>
      </TitleBar>
    </div>
  )
}

/** One chip for where it stands: what waits on you first, then what runs, then neither; nothing until either is known. */
function standingOf(
  { yours, needs, onYours, inProgress }: Pick<ProjectHeaderProps, 'yours' | 'needs' | 'onYours' | 'inProgress'>,
  t: ProjectHeaderText,
): { status: TaskStatus; state: ReactNode | null } {
  if (yours === undefined && inProgress === undefined) return { status: TaskStatus.Done, state: null }
  if (yours !== undefined && yours > 0)
    return {
      status: TaskStatus.Yours,
      state: (
        <WorkStatus
          bare
          yours={yours}
          align="start"
          {...(onYours === undefined ? {} : { onYours })}
          {...(needs === undefined ? {} : { needs })}
        />
      ),
    }
  if (inProgress !== undefined && inProgress > 0) return { status: TaskStatus.Running, state: workStatusText.running(inProgress) }
  return { status: TaskStatus.Done, state: t.quiet }
}

/** ⋯: the home's layout, then what the project is made of, each opening where it lives. */
function More({
  parts,
  panes,
  label,
  madeOf,
  automations,
}: {
  parts: ReadonlyArray<ProjectPart>
  panes: PaneLayoutProps | undefined
  label: string
  madeOf: string
  /** C: the project's automations, a way in from ⋯, its violet dot on ⋯ where one paused itself. */
  automations?: { on: boolean; needsYou: boolean; onOpen: () => void }
}) {
  if (parts.length === 0 && panes === undefined) return null
  return (
    <Menu
      label={label}
      align="end"
      width={280}
      trigger={
        <ChromeButton
          icon="more"
          label={label}
          compact
          {...(automations?.needsYou === true ? { mark: 'An automation needs you', 'data-lab-yours': '' } : {})}
        />
      }
    >
      {automations !== undefined && (
        <MenuItem
          icon="automation"
          {...(automations.needsYou ? { hint: <span data-lab-hint-yours>Needs you</span> } : {})}
          onSelect={automations.onOpen}
        >
          Automations
        </MenuItem>
      )}
      {panes !== undefined && <PaneLayoutGroup {...panes} />}
      {parts.length > 0 && (
        <MenuGroup label={madeOf}>
          {parts.map((part) => (
            <MenuItem
              key={part.id}
              lead={
                part.brand === undefined ? <span className={s.noMark} aria-hidden="true" /> : <BrandMark brand={part.brand} size={14} />
              }
              {...(part.openLabel === undefined ? {} : { hint: part.openLabel })}
              disabled={part.onOpen === undefined}
              onSelect={() => part.onOpen?.()}
            >
              {part.name}
            </MenuItem>
          ))}
        </MenuGroup>
      )}
    </Menu>
  )
}
