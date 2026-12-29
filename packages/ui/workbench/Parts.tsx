import { type ReactNode, type RefObject, useEffect, useState } from 'react'
import { createPortal } from 'react-dom'

import { ProjectHeader } from '../src/chrome/ProjectHeader/ProjectHeader'
import { device } from '../src/foundations/device'
import { Icon } from '../src/foundations/Icon/Icon'
import { ProjectMark } from '../src/foundations/ProjectMark/ProjectMark'
import { Room } from '../src/foundations/vocabulary'
import { NeedLine, NeedList } from '../src/home/NeedLine/NeedLine'
import { Button } from '../src/primitives/Button/Button'
import { MenuGroup, MenuItem, MenuSeparator } from '../src/primitives/Menu/Menu'
import { Spinner } from '../src/primitives/Spinner/Spinner'
import { Home, type HomeNeed } from '../src/screens/Home/Home'
import { cx } from '../src/lib/dom/cx'
import { type Computer, type ComputerId, workspaceProjects, type Need } from './data'
import s from './workbench.module.css'

/* What the three directions share: a computer's Home and a project's screen, its calls, the menu of computers and its chip. */

/** How a computer's connection stands in the prototype: there, gone, or coming back. */
export type Link = 'up' | 'down' | 'back'

/** What was said to a call answered where it is. */
export type Answers = Readonly<Record<string, 'Allowed' | 'Denied'>>

/** A computer's name as the window says it: this one's by the system, a workspace's by its own. */
export const nameOf = (computer: Computer) => (computer.kind === 'local' ? device.This : computer.name)

/** One call, as the workspace's line draws it: a permission answered in place, anything else opening its task. */
function line(need: Need, answers: Answers, onAnswer: (id: string, said: 'Allowed' | 'Denied') => void, onOpen: () => void): ReactNode {
  const said = answers[need.id]
  return (
    <NeedLine
      kind={said ?? need.kind}
      project={need.project}
      task={need.task}
      title={need.title}
      {...(need.command === undefined ? {} : { command: need.command })}
      {...(need.brief === undefined ? {} : { brief: need.brief })}
      {...(said === undefined
        ? {}
        : { answer: { said: 'Once', note: `in ${need.project.name}`, ...(said === 'Denied' ? { denied: true } : {}) } })}
      {...(need.answers === true ? {} : { onOpen })}
      actions={
        said !== undefined ? undefined : need.answers === true ? (
          <>
            <Button size="small" onClick={() => onAnswer(need.id, 'Denied')}>
              Deny
            </Button>
            <Button size="small" variant="signal" onClick={() => onAnswer(need.id, 'Allowed')}>
              Allow once
            </Button>
          </>
        ) : (
          <Button size="small" onClick={onOpen}>
            {need.kind === 'Decision' ? 'Decide' : 'Review'}
          </Button>
        )
      }
    />
  )
}

export const needsOf = (
  needs: ReadonlyArray<Need>,
  answers: Answers,
  onAnswer: (id: string, said: 'Allowed' | 'Denied') => void,
  onOpen: (projectId: string) => void,
): HomeNeed[] =>
  needs.map((need) => ({
    key: need.id,
    project: need.project,
    ...(answers[need.id] === undefined ? {} : { answered: true }),
    line: line(need, answers, onAnswer, () => onOpen(need.project.seed)),
  }))

/** How many calls still wait on the person, of these. */
export const waitingOf = (needs: ReadonlyArray<Need>, answers: Answers) => needs.filter((need) => answers[need.id] === undefined).length

/** A computer's Home, as the app draws it: what waits on you there, what runs and what the loop did, and its projects. */
export function ComputerWorkspace({
  computer,
  answers,
  onAnswer,
  onOpenProject,
  onNewProject,
  className,
}: {
  computer: Computer
  answers: Answers
  onAnswer: (id: string, said: 'Allowed' | 'Denied') => void
  onOpenProject: (id: string) => void
  onNewProject: () => void
  className?: string
}) {
  const waiting = waitingOf(computer.needs, answers)
  return (
    <Home
      {...(className === undefined ? {} : { className })}
      needs={needsOf(computer.needs, answers, onAnswer, onOpenProject)}
      waiting={waiting}
      running={computer.running}
      since={computer.since}
      looked={computer.looked}
      projects={workspaceProjects(computer).map((p) => ({
        ...p,
        yours: computer.needs.filter((n) => n.project.seed === p.id && answers[n.id] === undefined).length,
      }))}
      onOpenProject={onOpenProject}
      onNewProject={onNewProject}
      onTalk={onOpenProject}
    />
  )
}

/** A project open in its tab: its header, and what waits on you in it, else a calm line. */
export function ProjectScreen({
  computer,
  projectId,
  answers,
  onAnswer,
  place,
}: {
  computer: Computer
  projectId: string
  answers: Answers
  onAnswer: (id: string, said: 'Allowed' | 'Denied') => void
  /** Where it is, said under its header, where the window holds several computers' projects. */
  place?: ReactNode
}) {
  const [room, setRoom] = useState(Room.Both)
  const project = computer.projects.find((p) => p.id === projectId)
  if (project === undefined) return null
  const needs = computer.needs.filter((need) => need.project.seed === projectId)
  const running = computer.running.filter((run) => run.project.seed === projectId)
  return (
    <div className={s.project}>
      <ProjectHeader
        name={project.ref.name}
        seed={project.ref.seed}
        ink={project.ref.ink}
        yours={waitingOf(needs, answers)}
        inProgress={running.length}
        room={room}
        onRoom={setRoom}
      />
      <div className={s.projectBody}>
        {place}
        {needs.length > 0 && (
          <NeedList whose={false} headingLevel={3}>
            {needsOf(needs, answers, onAnswer, () => undefined).map((need) => (
              <div key={need.key}>{need.line}</div>
            ))}
          </NeedList>
        )}
        <ul className={s.runs}>
          {running.map((run) => (
            <li key={run.id}>
              <ProjectMark seed={project.ref.seed} ink={project.ref.ink} size={18} running />
              <span>{run.title}</span>
            </li>
          ))}
          {running.length === 0 && needs.length === 0 && <li className={s.quiet}>{project.note ?? 'Nothing running here now.'}</li>}
        </ul>
      </div>
    </div>
  )
}

/** The menu of computers: this one and each workspace, with where each is and how it stands, then connecting and managing them. */
export function ComputerItems({
  computers,
  current,
  links,
  onPick,
  hintOf,
}: {
  computers: ReadonlyArray<Computer>
  /** The computer the window shows, where it shows one. */
  current?: ComputerId
  links: Readonly<Record<string, Link>>
  onPick: (id: ComputerId) => void
  /** What a row says at its end; by default, whether the window is on it, and a dropped connection. */
  hintOf?: (computer: Computer) => string | undefined
}) {
  const hint = (computer: Computer) =>
    hintOf?.(computer) ?? (computer.id === current ? 'This window' : links[computer.id] === 'down' ? 'Disconnected' : undefined)
  return (
    <>
      <MenuGroup label="Computers">
        {computers.map((computer) => (
          <MenuItem
            key={computer.id}
            lead={<Icon name={computer.kind === 'local' ? 'computer' : links[computer.id] === 'down' ? 'unlinked' : 'home'} />}
            {...(hint(computer) === undefined ? {} : { hint: hint(computer) })}
            {...(computer.address === undefined ? {} : { description: <span className={s.target}>{computer.address}</span> })}
            onSelect={() => onPick(computer.id)}
          >
            {nameOf(computer)}
          </MenuItem>
        ))}
      </MenuGroup>
      <MenuSeparator />
      <MenuItem icon="plus" onSelect={() => undefined}>
        Connect a workspace…
      </MenuItem>
      <MenuItem icon="gear" onSelect={() => undefined}>
        Manage workspaces…
      </MenuItem>
    </>
  )
}

/** The chip a computer is named by in the bar: its mark, its name, and a dropped connection said in it. */
export function ComputerChip({
  computer,
  link,
  caret = false,
  elsewhere = 0,
  className,
  ...rest
}: {
  computer: Computer
  link: Link
  caret?: boolean
  /** Calls waiting on the person on the other computers: a violet dot, as a tab has for its own. */
  elsewhere?: number
  className?: string
} & Omit<React.ComponentProps<'button'>, 'children'>) {
  const down = link === 'down'
  return (
    <button
      type="button"
      className={cx(s.chip, className)}
      data-down={down || undefined}
      aria-label={`${nameOf(computer)}${down ? ', disconnected' : ''}${elsewhere > 0 ? `, ${elsewhere} waiting on other computers` : ''}. Computers`}
      {...rest}
    >
      {link === 'back' ? (
        <Spinner size="small" />
      ) : (
        <Icon name={computer.kind === 'local' ? 'computer' : down ? 'unlinked' : 'home'} size={13} />
      )}
      <span className={s.chipName}>{nameOf(computer)}</span>
      {down && <span className={s.chipDown}>Disconnected</span>}
      {link === 'back' && <span className={s.chipQuiet}>Reconnecting…</span>}
      {elsewhere > 0 && <span className={s.dot} aria-hidden="true" />}
      {caret && <Icon name="chevronD" size={11} className={s.caret} />}
    </button>
  )
}

/**
 * Puts something of the prototype's into what a kit component drew, where it
 * has no place for it yet: a mark on a tab, a word after a heading. It finds
 * its places after each change under `within`, and draws into each by portal,
 * so the component stays the kit's own.
 */
export function Into({
  within,
  selector,
  keyOf,
  render,
  at = 'end',
}: {
  within: RefObject<HTMLElement | null>
  selector: string
  /** The place's key, or null to leave it. */
  keyOf: (element: HTMLElement) => string | null
  render: (key: string) => ReactNode
  at?: 'end' | 'start'
}) {
  const [places, setPlaces] = useState<ReadonlyArray<{ key: string; element: HTMLElement }>>([])
  // After the commit, when the element it looks within has its ref.
  useEffect(() => {
    const root = within.current
    if (root === null) return
    const scan = () => {
      const seen = new Set<string>()
      // The kit draws some things twice, one hidden for its motion: only what shows takes a place.
      const shown = [...root.querySelectorAll<HTMLElement>(selector)].filter((element) => element.getClientRects().length > 0)
      const found = shown.flatMap((element) => {
        const key = keyOf(element)
        // A place drawn twice for a moment (a tab leaving as another comes) takes it once.
        if (key === null || seen.has(key)) return []
        seen.add(key)
        let slot = element.querySelector<HTMLElement>(':scope > [data-into]')
        if (slot === null) {
          slot = document.createElement('span')
          slot.dataset['into'] = ''
          slot.className = s.into ?? ''
          if (at === 'start') element.prepend(slot)
          else element.append(slot)
        }
        return [{ key, element: slot }]
      })
      setPlaces((was) =>
        was.length === found.length && was.every((one, i) => one.key === found[i]?.key && one.element === found[i]?.element) ? was : found,
      )
    }
    scan()
    const watch = new MutationObserver(scan)
    watch.observe(root, { childList: true, subtree: true })
    return () => watch.disconnect()
  })
  return <>{places.map(({ key, element }) => createPortal(render(key), element, key))}</>
}

/** What an element says itself, leaving out what the prototype put into it. */
export const ownText = (element: HTMLElement) =>
  [...element.childNodes]
    .filter((node) => !(node instanceof HTMLElement && node.dataset['into'] !== undefined))
    .map((node) => node.textContent ?? '')
    .join('')
    .trim()

/** The window the prototype draws, at the app's size or its narrowest. */
export function WindowFrame({ narrow, children }: { narrow: boolean; children: ReactNode }) {
  return <div className={cx(s.window, narrow && s.narrow)}>{children}</div>
}
