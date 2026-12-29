import { useState } from 'react'

import { ProjectTabs } from '../src/chrome/ProjectTabs/ProjectTabs'
import { WindowButtons } from '../src/chrome/WindowButtons/WindowButtons'
import { Button } from '../src/primitives/Button/Button'
import { IconButton } from '../src/primitives/IconButton/IconButton'
import { Menu } from '../src/primitives/Menu/Menu'
import { cx } from '../src/lib/dom/cx'
import type { Computer, ComputerId } from './data'
import { type Answers, ComputerChip, ComputerWorkspace, ComputerItems, type Link, nameOf, ProjectScreen, waitingOf } from './Parts'
import s from './workbench.module.css'

/*
 * A: switch in place. The window's computer is one switcher at the start of
 * its bar, before the Home tab: this computer's name, or the workspace's. Its
 * menu is every computer, with where each is and how it stands, then
 * connecting and managing workspaces. Choosing one swaps the whole window in
 * place: that computer's tabs, its Home and its projects, each computer
 * keeping its own tabs as they were. One computer at a time. A dropped
 * connection shows in the switcher, with Reconnect beside it, and the window
 * stays as it was, readable.
 */

export interface DirectionProps {
  computers: ReadonlyArray<Computer>
  /** Which computer the window opens on, from the foot's `h`. */
  on: ComputerId
  onOn: (id: ComputerId) => void
  links: Readonly<Record<string, Link>>
  onReconnect: (id: ComputerId) => void
  answers: Answers
  onAnswer: (id: string, said: 'Allowed' | 'Denied') => void
  /** The switcher's menu opens, for its screenshot. */
  menu: boolean
  onMenu: (open: boolean) => void
  /** The window is at its narrowest. */
  narrow: boolean
}

export function DirectionA({ computers, on, onOn, links, onReconnect, answers, onAnswer, menu, onMenu }: DirectionProps) {
  // Each computer's own tabs, and the one with the window: null for its Home.
  const [tabs, setTabs] = useState<Readonly<Record<string, { open: ReadonlyArray<string>; current: string | null }>>>({})
  const computer = computers.find((one) => one.id === on) ?? computers[0]
  if (computer === undefined) return null
  const mine = tabs[computer.id] ?? { open: computer.open, current: null }
  const set = (next: Partial<typeof mine>) => setTabs((was) => ({ ...was, [computer.id]: { ...mine, ...next } }))
  const link = links[computer.id] ?? 'up'
  const open = (id: string) => set({ open: mine.open.includes(id) ? mine.open : [...mine.open, id], current: id })
  // What waits on the person on the other computers, which this one's tabs don't show: a dot on the switcher.
  const elsewhere = computers
    .filter((c) => c.id !== computer.id && links[c.id] !== 'down')
    .reduce((n, c) => n + waitingOf(c.needs, answers), 0)
  return (
    <>
      <div className={s.bar}>
        <WindowButtons look="dots" buttons={['close', 'minimize', 'maximize']} side="start" className={s.lights} />
        <span className={s.switcher}>
          <Menu
            label="Computers"
            align="start"
            width={300}
            descriptions="under"
            open={menu}
            onOpenChange={onMenu}
            trigger={<ComputerChip computer={computer} link={link} caret elsewhere={elsewhere} />}
          >
            <ComputerItems
              computers={computers}
              current={computer.id}
              links={links}
              onPick={onOn}
              hintOf={(c) => {
                if (c.id === computer.id) return 'This window'
                if (links[c.id] === 'down') return 'Disconnected'
                const n = waitingOf(c.needs, answers)
                return n === 0 ? undefined : n === 1 ? '1 needs you' : `${n} need you`
              }}
            />
          </Menu>
          {link === 'down' && (
            <Button size="small" onClick={() => onReconnect(computer.id)}>
              Reconnect
            </Button>
          )}
        </span>
        <ProjectTabs
          lights="none"
          className={s.inBar}
          tabs={computer.projects
            .filter((p) => mine.open.includes(p.id))
            .map((p) => ({
              id: p.id,
              name: p.ref.name,
              seed: p.ref.seed,
              ink: p.ref.ink,
              running: p.running,
              yours: waitingOf(
                computer.needs.filter((n) => n.project.seed === p.id),
                answers,
              ),
            }))}
          others={computer.projects
            .filter((p) => !mine.open.includes(p.id))
            .map((p) => ({ id: p.id, name: p.ref.name, seed: p.ref.seed, ink: p.ref.ink, running: p.running, yours: 0 }))}
          current={mine.current}
          yours={waitingOf(computer.needs, answers)}
          onSelect={(id) => set({ current: id })}
          onOpen={open}
          onNewProject={() => undefined}
          onClose={(id) => set({ open: mine.open.filter((one) => one !== id), current: mine.current === id ? null : mine.current })}
          end={<IconButton icon="gear" label="Settings" kbd="Ctrl+," size="small" />}
        />
      </div>
      <div className={cx(s.body, link === 'down' && s.stale)} aria-label={`${nameOf(computer)}’s work`}>
        {mine.current === null ? (
          <ComputerWorkspace
            key={computer.id}
            computer={computer}
            answers={answers}
            onAnswer={onAnswer}
            onOpenProject={open}
            onNewProject={() => undefined}
          />
        ) : (
          <ProjectScreen
            key={`${computer.id}:${mine.current}`}
            computer={computer}
            projectId={mine.current}
            answers={answers}
            onAnswer={onAnswer}
          />
        )}
      </div>
    </>
  )
}
