import { useRef, useState } from 'react'

import { ProjectTabs } from '../src/chrome/ProjectTabs/ProjectTabs'
import { ChromeButton } from '../src/chrome/ChromeButton/ChromeButton'
import { Icon } from '../src/foundations/Icon/Icon'
import { ProjectList } from '../src/home/ProjectList/ProjectList'
import { Button } from '../src/primitives/Button/Button'
import { Tooltip } from '../src/primitives/HoverCard/HoverCard'
import { IconButton } from '../src/primitives/IconButton/IconButton'
import { Menu } from '../src/primitives/Menu/Menu'
import { Spinner } from '../src/primitives/Spinner/Spinner'
import { VisuallyHidden } from '../src/primitives/VisuallyHidden/VisuallyHidden'
import { Home } from '../src/screens/Home/Home'
import { cx } from '../src/lib/dom/cx'
import type { Computer, ComputerId } from './data'
import type { DirectionProps } from './DirectionA'
import { ComputerItems, Into, nameOf, needsOf, ownText, ProjectScreen, waitingOf } from './Parts'
import s from './workbench.module.css'

/*
 * B: every workspace in one window. Nothing to switch: projects from every
 * computer sit side by side, in one strip of tabs and on one Home. A
 * project on a workspace carries a small mark of where it is on its tab (named in
 * full on hover); the Home's calls say where their project is, and its
 * projects are listed by computer, each workspace with how its connection stands.
 * A new project asks where it goes: each computer's list has its own +. The
 * bar's end keeps the Computers menu.
 */

/** A tab's id, by its computer and its project: two workspaces may each have a project of one name. */
const tabId = (computer: ComputerId, project: string) => `${computer}/${project}`

export function DirectionB({ computers, links, onReconnect, answers, onAnswer, menu, onMenu }: DirectionProps) {
  const [open, setOpen] = useState<ReadonlyArray<string>>(() => computers.flatMap((c) => c.open.map((p) => tabId(c.id, p))))
  const [current, setCurrent] = useState<string | null>(null)
  const bar = useRef<HTMLDivElement>(null)
  const stream = useRef<HTMLDivElement>(null)
  // Tabs opened before the crowded case was turned on or off stay; those of computers no longer listed go.
  const all = computers.flatMap((c) => c.projects.map((p) => ({ computer: c, project: p, id: tabId(c.id, p.id) })))
  const shown = open.flatMap((id) => all.filter((one) => one.id === id))
  const openOne = (id: string) => {
    setOpen((was) => (was.includes(id) ? was : [...was, id]))
    setCurrent(id)
  }
  const at = current === null ? undefined : all.find((one) => one.id === current)
  const remoteByName = new Map(computers.filter((c) => c.kind !== 'local').flatMap((c) => c.projects.map((p) => [p.ref.name, c] as const)))
  const needs = computers.flatMap((c) => c.needs.map((need) => ({ need, computer: c })))
  return (
    <>
      <div className={s.bar} ref={bar}>
        <ProjectTabs
          lights="drawn"
          className={s.inBar}
          tabs={shown.map(({ computer, project, id }) => ({
            id,
            name: project.ref.name,
            seed: project.ref.seed,
            ink: project.ref.ink,
            running: project.running && links[computer.id] !== 'down',
            yours: waitingOf(
              computer.needs.filter((n) => n.project.seed === project.id),
              answers,
            ),
          }))}
          others={all
            .filter((one) => !open.includes(one.id))
            .map(({ project, id }) => ({
              id,
              name: project.ref.name,
              seed: project.ref.seed,
              ink: project.ref.ink,
              running: false,
              yours: 0,
            }))}
          current={current}
          yours={waitingOf(
            computers.flatMap((c) => c.needs),
            answers,
          )}
          onSelect={setCurrent}
          onOpen={openOne}
          onNewProject={() => undefined}
          onClose={(id) => {
            setOpen((was) => was.filter((one) => one !== id))
            if (current === id) setCurrent(null)
          }}
          end={
            <span className={s.end}>
              <Menu
                label="Computers"
                align="end"
                width={300}
                descriptions="under"
                open={menu}
                onOpenChange={onMenu}
                trigger={<ChromeButton icon="plug" label="Computers" compact />}
              >
                <ComputerItems
                  computers={computers}
                  links={links}
                  onPick={() => setCurrent(null)}
                  hintOf={(c) => (links[c.id] === 'down' ? 'Disconnected' : c.kind === 'local' ? undefined : 'Connected')}
                />
              </Menu>
              <IconButton icon="gear" label="Settings" kbd="Ctrl+," size="small" />
            </span>
          }
        />
        {/* Where each project on a workspace is: a small mark on its tab, said in full on hover. */}
        <Into
          within={bar}
          selector="li[data-move] > button"
          keyOf={(button) => {
            const id = button.parentElement?.dataset['move'] ?? ''
            return id.startsWith('here/') ? null : id
          }}
          render={(id) => {
            const one = all.find((tab) => tab.id === id)
            if (one === undefined) return null
            const down = links[one.computer.id] === 'down'
            return (
              <Tooltip label={`${one.project.ref.name}, on ${nameOf(one.computer)}${down ? ' (disconnected)' : ''}`} placement="below">
                <span className={cx(s.place, down && s.placeDown)}>
                  <Icon name={down ? 'unlinked' : 'home'} size={11} />
                  <VisuallyHidden>, on {nameOf(one.computer)}</VisuallyHidden>
                </span>
              </Tooltip>
            )
          }}
        />
      </div>
      <div className={s.body}>
        {at === undefined ? (
          <div className={s.everyWorkspace} ref={stream}>
            <Home
              className={s.workspaceWithout}
              needs={needs.flatMap(({ need }) => needsOf([need], answers, onAnswer, () => undefined))}
              waiting={waitingOf(
                needs.map(({ need }) => need),
                answers,
              )}
              running={computers.flatMap((c) => (links[c.id] === 'down' ? [] : c.running))}
              since={computers.flatMap((c) => c.since)}
              looked="3 h ago"
              projects={[]}
            />
            {/* The Home's calls each say where their project is, where it is on a workspace. */}
            <Into
              within={stream}
              selector="main h3"
              keyOf={(heading) => {
                const name = ownText(heading)
                return remoteByName.has(name) ? name : null
              }}
              render={(name) => {
                const computer = remoteByName.get(name)
                return computer === undefined ? null : (
                  <span className={s.placeWord}>
                    <Icon name="home" size={12} />
                    on {nameOf(computer)}
                  </span>
                )
              }}
            />
            <div className={s.byComputer}>
              {computers.map((computer) => (
                <ComputerGroup
                  key={computer.id}
                  computer={computer}
                  link={links[computer.id] ?? 'up'}
                  onReconnect={() => onReconnect(computer.id)}
                  onOpen={(project) => openOne(tabId(computer.id, project))}
                  answers={answers}
                />
              ))}
            </div>
          </div>
        ) : (
          <ProjectScreen
            key={at.id}
            computer={at.computer}
            projectId={at.project.id}
            answers={answers}
            onAnswer={onAnswer}
            {...(at.computer.kind === 'local'
              ? {}
              : {
                  place: (
                    <p className={s.placeLine}>
                      <Icon name={links[at.computer.id] === 'down' ? 'unlinked' : 'home'} size={13} />
                      On {nameOf(at.computer)}
                      <span className={s.target}>{at.computer.address}</span>
                    </p>
                  ),
                })}
          />
        )}
      </div>
    </>
  )
}

/** One computer's projects, under its name and how its connection stands, with a new project's + of its own. */
function ComputerGroup({
  computer,
  link,
  onReconnect,
  onOpen,
  answers,
}: {
  computer: Computer
  link: 'up' | 'down' | 'back'
  onReconnect: () => void
  onOpen: (project: string) => void
  answers: DirectionProps['answers']
}) {
  return (
    <section className={cx(s.group, link === 'down' && s.stale)} aria-label={nameOf(computer)}>
      <header className={s.groupHead}>
        <Icon name={computer.kind === 'local' ? 'computer' : link === 'down' ? 'unlinked' : 'home'} size={13} />
        <span className={s.groupName}>{nameOf(computer)}</span>
        {link === 'down' ? (
          <>
            <span className={s.chipDown}>Disconnected</span>
            <Button size="small" onClick={onReconnect}>
              Reconnect
            </Button>
          </>
        ) : link === 'back' ? (
          <span className={s.chipQuiet}>
            <Spinner size="small" /> Reconnecting…
          </span>
        ) : (
          computer.kind !== 'local' && <span className={s.chipQuiet}>Connected</span>
        )}
        <IconButton icon="plus" label={`New project on ${nameOf(computer)}`} size="small" className={s.groupAdd} />
      </header>
      <ProjectList
        className={s.groupList}
        projects={computer.projects.map((p) => ({
          id: p.id,
          project: p.ref,
          yours: computer.needs.filter((n) => n.project.seed === p.id && answers[n.id] === undefined).length,
          tasks:
            link === 'down'
              ? []
              : computer.running
                  .filter((run) => run.project.seed === p.id)
                  .map((run) => ({ id: run.id, ...(run.status === undefined ? {} : { status: run.status }) })),
          ...(p.note === undefined ? {} : { note: p.note }),
        }))}
        onOpenProject={onOpen}
      />
    </section>
  )
}
