import { type ReactElement, type ReactNode, useLayoutEffect, useState } from 'react'
import { createPortal } from 'react-dom'
import { AcceptCard, Board, BoardColumn, BoardEmpty, BoardList, CallCard, NextRow, SettledRow, WorkCard } from '@althar/ui/board'
import { ChromeButton, ProjectHeader } from '@althar/ui/chrome'
import { Brand, BoardLane, chord, Icon, keys, ProjectInk, Room } from '@althar/ui/foundations'
import { NeedLine } from '@althar/ui/home'
import { Button, LinkButton, Menu, MenuGroup, MenuItem, MenuSeparator, Spinner } from '@althar/ui/primitives'
import { Home, type HomeNeed, type HomeProject, type HomeRun, HomeWelcome } from '@althar/ui/screens'

import { NEXT, READY, RUNNING, SETTLED } from '../../../../packages/ui/src/fixtures/work/board'
import h from '../../src/renderer/features/homes/Homes.module.css'
import { onPc } from './platform'
import { backWords, downWords, iconOf, isHere, type LabHome, type LabProject, runningOf, yoursOf } from './world'
import p from './parts.module.css'

/*
 * What every direction is made of, on the kit and the homes feature's own
 * styles: the homes' menu, a home's chip, the line a screen has while its
 * home is down or waking, a project's screen (its header and board), the
 * home's screen, and a new home's welcome. Where a screen has no slot for
 * what a direction adds, `Into` puts it there, as the slot it would grow.
 */

export const noop = () => {}
export const SWITCH_KEY = chord(keys.mod, keys.shift, 'H')

/** Puts what the lab adds into a screen that has no slot for it yet: at the start or end of what `selector` finds, or beside it. */
export function Into({
  selector,
  where = 'start',
  children,
}: {
  selector: string
  where?: 'start' | 'end' | 'before' | 'after'
  children: ReactNode
}) {
  const [host, setHost] = useState<HTMLElement | null>(null)
  useLayoutEffect(() => {
    const target = document.querySelector(selector)
    if (target === null) return
    const element = document.createElement('div')
    element.className = p.into!
    if (where === 'start') target.prepend(element)
    else if (where === 'end') target.append(element)
    else if (where === 'before') target.before(element)
    else target.after(element)
    // oxlint-disable-next-line react/set-state-in-effect -- the host is made in another component's DOM, once it's drawn.
    setHost(element)
    return () => element.remove()
  }, [selector, where])
  return host === null ? null : createPortal(children, host)
}

// ── Words ──────────────────────────────────────────────────────────────────

export const seedOf = (project: LabProject) => project.name.toLowerCase()

/** A project as the home's screen names it: by its name, and where it isn't on this computer, its home's. */
export const refOf = (project: LabProject, home: LabHome, labelled: boolean) => ({
  seed: seedOf(project),
  ink: project.ink,
  name: labelled && home.kind !== 'here' ? `${project.name} · ${home.name}` : project.name,
})

/** What waits on you there, as the tabs draw it: a violet dot, and how many. */
export function Yours({ n }: { n: number }) {
  if (n === 0) return null
  return (
    <span className={p.yours}>
      <span className={p.dot} aria-hidden="true" />
      {n}
    </span>
  )
}

/** How a home stands, in the menu's quiet hint: what waits, what runs, or when it was last opened. */
const hintOf = (home: LabHome, on: string | null) => {
  if (home.key === on) return 'This window'
  if (home.standing === 'down' || home.standing === 'asleep') return undefined
  const yours = yoursOf(home)
  if (yours > 0) return <Yours n={yours} />
  const running = runningOf(home)
  if (running > 0) return `${running} running`
  return home.opened
}

/** Under its name: where it is reached, or why it can't be. */
const describe = (home: LabHome) => {
  if (home.standing === 'down') return <span className={p.down}>{downWords(home)}</span>
  if (home.standing === 'asleep') return <span className={p.quiet}>Asleep · wakes when you open it</span>
  if (home.standing === 'waking') return <span className={p.quiet}>Waking…</span>
  if (home.where === undefined) return undefined
  return <span className={h.target}>{home.where}</span>
}

export function HomeGlyph({ home, size = 14 }: { home: LabHome; size?: number }) {
  if (home.standing === 'waking') return <Spinner size="small" />
  return <Icon name={home.standing === 'down' ? 'unlinked' : iconOf(home)} size={size} />
}

// ── The homes' menu ────────────────────────────────────────────────────────

/**
 * The homes' menu, as the chip's is today (Computers), with every home in it: this computer first (on a PC, with its
 * distros under On this PC, as the WSL lab groups them), then the others; what waits on you in each, or how it
 * stands; then Connect a home…, Manage homes…, a worker, a phone. Picked, a home takes the window in place.
 */
export function HomesMenu({
  homes,
  on,
  trigger,
  open,
  onOpenChange,
  onPick,
  onReconnect,
  onConnect,
  onManage,
  label = 'Homes',
  align = 'end',
}: {
  homes: readonly LabHome[]
  /** The home the window is on, where it's on one. */
  on: string | null
  trigger: ReactElement
  open: boolean
  onOpenChange: (open: boolean) => void
  onPick: (key: string) => void
  onReconnect?: (key: string) => void
  onConnect: () => void
  onManage: () => void
  label?: string
  align?: 'start' | 'end'
}) {
  const item = (home: LabHome) => {
    const hint = hintOf(home, on)
    const description = describe(home)
    return (
      <MenuItem
        key={home.key}
        lead={<HomeGlyph home={home} />}
        onSelect={() => onPick(home.key)}
        {...(hint === undefined ? {} : { hint })}
        {...(description === undefined ? {} : { description })}
      >
        {home.name}
      </MenuItem>
    )
  }
  const here = homes.filter(isHere)
  const elsewhere = homes.filter((home) => !isHere(home))
  const current = homes.find((home) => home.key === on)
  return (
    <Menu label={label} trigger={trigger} align={align} width={310} descriptions="under" open={open} onOpenChange={onOpenChange}>
      {current?.standing === 'down' && onReconnect !== undefined && (
        <>
          <MenuItem icon="reload" description={downWords(current)} onSelect={() => onReconnect(current.key)}>
            {backWords(current)}
          </MenuItem>
          <MenuSeparator />
        </>
      )}
      {onPc && here.length > 1 ? (
        <>
          <MenuGroup label="On this PC">{here.map(item)}</MenuGroup>
          <MenuSeparator />
          <MenuGroup label="Elsewhere">{elsewhere.map(item)}</MenuGroup>
        </>
      ) : (
        <MenuGroup label="Homes">{homes.map(item)}</MenuGroup>
      )}
      <MenuSeparator />
      <MenuItem icon="plus" onSelect={onConnect}>
        Connect a home…
      </MenuItem>
      {homes.length > 1 && (
        <MenuItem icon="gear" onSelect={onManage}>
          Manage homes…
        </MenuItem>
      )}
      <MenuSeparator />
      <MenuItem icon="plus" onSelect={noop}>
        Add a worker…
      </MenuItem>
      <MenuSeparator />
      <MenuItem icon="phone" onSelect={noop}>
        Pair a phone…
      </MenuItem>
    </Menu>
  )
}

/** Today's chip in this computer's window: the plug, Computers. */
export function PlugChip(props: { onClick?: () => void }) {
  return <ChromeButton icon="plug" label="Computers" kbd={SWITCH_KEY} compact {...props} />
}

/** A home's chip, as a home's window has it at the bar's end today: its name, and how its connection stands. */
export function HomeChip({ home, ...rest }: { home: LabHome } & React.ComponentProps<'button'>) {
  const down = home.standing === 'down'
  return (
    <button type="button" className={h.chip} data-down={down || undefined} aria-label={`${home.name}. Homes`} title={home.where} {...rest}>
      <HomeGlyph home={home} size={13} />
      <span className={h.chipName}>{home.name}</span>
      {down && <span className={h.chipDown}>{home.kind === 'distro' ? 'Stopped' : 'Offline'}</span>}
      {home.standing === 'waking' && <span className={h.chipQuiet}>Waking…</span>}
    </button>
  )
}

// ── While a home is down ───────────────────────────────────────────────────

/** Over a screen whose home is down or waking: one quiet line saying so, and what's shown. What brings it back is beside its name in the bar. */
export function DownLine({ home, at = '22:40' }: { home: LabHome; at?: string }) {
  if (home.standing === 'live') return null
  const words =
    home.standing === 'waking'
      ? `${home.name} is waking. This is how it was at ${at}.`
      : home.standing === 'asleep'
        ? `${home.name} is asleep. This is how it was at ${at}.`
        : home.kind === 'distro'
          ? `${home.name} stopped. This is how it was then.`
          : `${home.name} has been offline since ${home.since ?? 'a while'}. This is how it was then.`
  return (
    <p className={p.downLine} data-down={home.standing === 'down' || undefined}>
      <span className={p.downGlyph}>
        <HomeGlyph home={home} size={13} />
      </span>
      <span className={p.downWords}>{words}</span>
    </p>
  )
}

// ── A project's screen ─────────────────────────────────────────────────────

/** A project's board, as its tab opens on it: its header, then what's up next, running, waiting on you, and settled. */
export function ProjectScreen({
  project,
  where,
  frozen = false,
  line,
}: {
  project: LabProject
  /** At the header's end: the home it's on, where the window doesn't say it already. */
  where?: ReactNode
  /** Its home is down: its board as last read, nothing to answer. */
  frozen?: boolean
  line?: ReactNode
}) {
  const running = project.running.map((title, i) => ({ ...RUNNING[i % RUNNING.length]!, task: String(300 + i * 7), title }))
  const next = project.running.length > 0 ? NEXT.slice(0, 2) : []
  const settled = SETTLED.slice(0, project.running.length > 0 ? 3 : 1)
  const calls = project.needs.filter((need) => need.kind !== 'Ready to accept')
  const ready = project.needs.find((need) => need.kind === 'Ready to accept')
  return (
    <div className={p.screen} data-frozen={frozen || undefined}>
      <ProjectHeader
        name={project.name}
        seed={seedOf(project)}
        ink={project.ink}
        yours={project.needs.length}
        inProgress={project.running.length}
        room={Room.Board}
        onRoom={noop}
        run={where}
      />
      {line}
      <div className={p.fill}>
        <Board label={`${project.name}’s work`}>
          <BoardColumn
            lane={BoardLane.Next}
            count={next.length}
            empty={
              <BoardEmpty title="Nothing queued" action={<LinkButton>Talk to the coordinator</LinkButton>}>
                Tell the coordinator what you want done. The tasks it plans line up here.
              </BoardEmpty>
            }
          >
            <BoardList>
              {next.map((row, i) => (
                <NextRow key={row.task} {...row} place={i + 1} />
              ))}
            </BoardList>
          </BoardColumn>
          <BoardColumn lane={BoardLane.Running} count={running.length}>
            {running.map((card) => (
              <WorkCard key={card.task} {...card} />
            ))}
          </BoardColumn>
          <BoardColumn lane={BoardLane.Yours} count={project.needs.length}>
            {calls.map((need) => (
              <CallCard
                key={need.title}
                kind={need.kind}
                title={need.title}
                because={need.brief ?? need.command ?? ''}
                options={need.kind === 'Decision' ? [...need.answers].reverse() : []}
                at="12m ago"
              />
            ))}
            {ready !== undefined && (
              <AcceptCard {...READY} title={ready.title} prs={[{ repo: 'ledger-api', number: 482, add: 88, del: 12 }]} />
            )}
          </BoardColumn>
          <BoardColumn lane={BoardLane.Settled} count={settled.length}>
            <BoardList>
              {settled.map((row) => (
                <SettledRow key={row.task} {...row} />
              ))}
            </BoardList>
          </BoardColumn>
        </Board>
      </div>
    </div>
  )
}

/** Where a project is, at its header's end: its home, in a word, as a quiet chip. */
export function WhereChip({ home }: { home: LabHome }) {
  return (
    <span className={p.where} title={home.where}>
      <HomeGlyph home={home} size={12} />
      {home.name}
    </span>
  )
}

// ── The home's screen ──────────────────────────────────────────────────────

export interface Answers {
  readonly said: Readonly<Record<string, string>>
  readonly onAnswer: (key: string, said: string) => void
}

/**
 * The kit's Home: what waits on you, what runs, and the projects, from the homes given. Down homes' calls are left
 * out where there are other homes (they can't be answered from here); a home on its own shows them as last read.
 */
export function HomeScreen({
  homes,
  labelled,
  answers,
  onOpen,
  onOpenProject,
  onNewProject,
  frozen = false,
}: {
  homes: readonly LabHome[]
  /** Its projects named with their home, where it isn't this computer. */
  labelled: boolean
  answers: Answers
  /** A call's title pressed: its project, on its home. */
  onOpen: (home: string, project: string) => void
  onOpenProject: (home: string, project: string) => void
  onNewProject?: () => void
  frozen?: boolean
}) {
  const needs: HomeNeed[] = []
  const running: HomeRun[] = []
  const projects: HomeProject[] = []
  for (const home of homes) {
    const reachable = home.standing !== 'down' || homes.length === 1
    for (const project of home.projects) {
      const ref = refOf(project, home, labelled)
      if (reachable)
        project.needs.forEach((need, i) => {
          const key = `${project.id}:${i}`
          const said = answers.said[key]
          needs.push({
            key,
            project: ref,
            answered: said !== undefined,
            line: (
              <NeedLine
                kind={need.kind}
                project={ref}
                title={need.title}
                {...(need.command === undefined ? {} : { command: need.command })}
                {...(need.brief === undefined ? {} : { brief: need.brief })}
                onOpen={() => onOpen(home.key, project.id)}
                {...(said === undefined ? {} : { answer: { said } })}
                actions={
                  frozen ? undefined : (
                    <>
                      {need.answers.map((answer, n) => (
                        <Button
                          key={answer}
                          size="small"
                          {...(n === need.answers.length - 1 ? { variant: 'signal' as const } : {})}
                          onClick={() => answers.onAnswer(key, answer)}
                        >
                          {answer}
                        </Button>
                      ))}
                    </>
                  )
                }
              />
            ),
          })
        })
      project.running.forEach((title, i) => running.push({ id: `${project.id}:r${i}`, project: ref, title }))
      projects.push({
        id: `${home.key}|${project.id}`,
        project: ref,
        yours: reachable ? project.needs.filter((_, i) => answers.said[`${project.id}:${i}`] === undefined).length : 0,
        ...(project.note === undefined ? {} : { note: project.note }),
      })
    }
  }
  const waiting = needs.filter((need) => need.answered !== true).length
  return (
    <Home
      needs={needs}
      waiting={waiting}
      running={running}
      since={[]}
      looked="2 h ago"
      projects={projects}
      onOpenProject={(id) => {
        const [home, project] = id.split('|')
        onOpenProject(home!, project!)
      }}
      {...(onNewProject === undefined ? {} : { onNewProject })}
    />
  )
}

// ── A new home ─────────────────────────────────────────────────────────────

/** A home just connected, as the kit's home welcome has it: what it is, what it has, and the ways in. */
export function NewHomeWelcome({ home }: { home: LabHome }) {
  return (
    <HomeWelcome
      name={home.name}
      at={home.where ?? home.name}
      machine={{ system: 'Debian 12', cores: 8, memory: 16 * 1024 ** 3, disk: { free: 980e9, size: 4e12 } }}
      git="2.39.5"
      needs={[
        { id: 'claude-code', name: 'Claude Code', brand: Brand.Anthropic, state: 'ready', note: '2.4.1' },
        { id: 'codex', name: 'Codex', brand: Brand.OpenAI, state: 'ready', note: '0.52.0' },
        { id: 'git', name: 'git', icon: 'branch', state: 'ready', note: '2.39.5' },
        { id: 'github', name: 'GitHub', brand: Brand.GitHub, state: 'ready', note: 'as ana' },
      ]}
      repositories={[
        { id: 'repo_photos', ink: ProjectInk.Ochre },
        { id: 'repo_backup', ink: ProjectInk.Slate },
      ]}
      found={['~/code/photos', '~/code/backup']}
      onDoor={noop}
      toured={false}
      onToured={noop}
      onCopy={noop}
      onGuide={noop}
      onSignIn={noop}
    />
  )
}
