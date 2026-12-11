import { useRef, useState } from 'react'

import { BackCrumb } from '../../chrome/BackCrumb/BackCrumb'
import { ProjectMark } from '../../foundations/ProjectMark/ProjectMark'
import type { ProjectRef } from '../../home/ProjectWord/ProjectWord'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { Menu, MenuGroup, MenuItem, MenuSeparator } from '../../primitives/Menu/Menu'
import s from './ChatBar.module.css'

/*
 * The bar over a chat open on the home, as wide as its conversation and on
 * its edges: the way back home, then the chat's title, which renames it in
 * place, as a task's does; at its end, Pin, and a menu of the rest: Rename,
 * Make it a task in one of the person's projects, and Archive. Each is there
 * when its callback is, so a chat put away offers only what it still can.
 * A chat not made yet shows them all, waiting, so nothing moves once it is.
 */

export interface ChatBarText {
  pin: string
  unpin: string
  /** The menu of the rest, and its button. */
  more: string
  rename: string
  /** Over the projects it can be made a task in. */
  makeTask: string
  archive: string
}

export const chatBarText: ChatBarText = {
  pin: 'Pin',
  unpin: 'Unpin',
  more: 'Chat options',
  rename: 'Rename',
  makeTask: 'Make it a task in',
  archive: 'Archive',
}

/** A project a chat can be made a task in. */
export interface ChatBarProject {
  id: string
  project: ProjectRef
}

/** The chat open, as its bar is given it. */
export interface HomeOpenChat {
  title: string
  /** Renames it, trimmed and different. Without it, the title is only read. */
  onRename?: (title: string) => void
  /** How long a title may be. */
  maxLength?: number
  pinned?: boolean
  /** Pins it, or takes its pin off. Without it, no Pin. */
  onPin?: (pinned: boolean) => void
  /** The projects it can be made a task in. */
  projects?: readonly ChatBarProject[]
  /** Makes it a task in a project, by the project's id. Without it, or without projects, not offered. */
  onMakeTask?: (projectId: string) => void
  /** Puts it away. Without it, no Archive. */
  onArchive?: () => void
  /** Not made yet: what can be done with it shows, and waits until it is. */
  waiting?: boolean
  text?: Partial<ChatBarText>
}

export interface ChatBarProps extends HomeOpenChat {
  /** Where back goes, and the key that goes there, said in its tooltip. */
  back: string
  backKey?: string
  onBack: () => void
}

export function ChatBar({
  back,
  backKey,
  onBack,
  title,
  onRename,
  maxLength,
  pinned = false,
  onPin,
  projects = [],
  onMakeTask,
  onArchive,
  waiting = false,
  text,
}: ChatBarProps) {
  const t = { ...chatBarText, ...text }
  const [renaming, setRenaming] = useState(false)
  // Rename picked from the menu: the field takes the focus, not the menu's button.
  const toField = useRef(false)
  const makeTask = onMakeTask !== undefined && projects.length > 0
  const menu = onRename !== undefined || makeTask || onArchive !== undefined
  return (
    <header className={s.bar}>
      <div className={s.row}>
        <div className={s.crumb}>
          <BackCrumb
            to={back}
            {...(backKey === undefined ? {} : { kbd: backKey })}
            onBack={onBack}
            title={title}
            titleLevel={2}
            {...(onRename === undefined || waiting ? {} : { onRename })}
            {...(maxLength === undefined ? {} : { maxLength })}
            editing={renaming}
            onEditingChange={setRenaming}
          />
        </div>
        <div className={s.moves}>
          {onPin && (
            <IconButton
              icon={pinned ? 'unpin' : 'pin'}
              label={pinned ? t.unpin : t.pin}
              tooltip="below"
              disabled={waiting}
              onClick={() => onPin(!pinned)}
            />
          )}
          {menu && (
            <Menu
              label={t.more}
              align="end"
              returnFocus={() => {
                const back = !toField.current
                toField.current = false
                return back
              }}
              trigger={<IconButton icon="more" label={t.more} tooltip="below" tooltipAlign="end" disabled={waiting} />}
            >
              {onRename && (
                <MenuItem
                  icon="pencil"
                  onSelect={() => {
                    toField.current = true
                    setRenaming(true)
                  }}
                >
                  {t.rename}
                </MenuItem>
              )}
              {makeTask && (
                <>
                  {onRename && <MenuSeparator />}
                  <MenuGroup label={t.makeTask}>
                    {projects.map(({ id, project }) => (
                      <MenuItem
                        key={id}
                        lead={<ProjectMark seed={project.seed} ink={project.ink} size={16} />}
                        onSelect={() => onMakeTask(id)}
                      >
                        {project.name}
                      </MenuItem>
                    ))}
                  </MenuGroup>
                </>
              )}
              {onArchive && (
                <>
                  {(onRename || makeTask) && <MenuSeparator />}
                  <MenuItem icon="archive" onSelect={onArchive}>
                    {t.archive}
                  </MenuItem>
                </>
              )}
            </Menu>
          )}
        </div>
      </div>
    </header>
  )
}
