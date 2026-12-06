import type { ReactNode } from 'react'
import { ProjectTabs, type ProjectTab, type WindowControls } from '@althar/ui/chrome'
import { Icon } from '@althar/ui/foundations'
import { Button } from '@althar/ui/primitives'

import h from '../../src/renderer/features/homes/Homes.module.css'
import { ConnectDialog, type LabHost, ManageDialog } from './ConnectDialog'
import {
  DownLine,
  HomeGlyph,
  HomeScreen,
  HomesMenu,
  HomeChip,
  Into,
  NewHomeWelcome,
  noop,
  PlugChip,
  ProjectScreen,
  refOf,
  seedOf,
  SWITCH_KEY,
  WhereChip,
  Yours,
} from './HomesMenu'
import { onPc } from './platform'
import { ALL, type Acts, type DirectionKey, type World } from './state'
import { backWords, downWords, type LabHome, type LabProject, runningOf } from './world'
import l from './lab.module.css'
import p from './parts.module.css'

/*
 * The window in each direction, live:
 *
 * A · Switch the window. The window is on one home at a time, named at the
 *     start of its bar; its menu swaps the whole window to another home in
 *     place, each home's tabs as they were left.
 * B · Home is every home. Home gathers what waits on you in every home, and
 *     each home's standing over it; the tabs are the home the window is on,
 *     and acting on another home's call takes the window there.
 * C · One window, every home. Nothing to switch: every home's projects share
 *     the one bar and Home, and a project says its home where it matters.
 */

const WINDOWS: WindowControls = { look: 'windows', start: [], end: ['minimize', 'maximize', 'close'] }

interface Props {
  readonly world: World
  readonly act: Acts
}

const find = (world: World, key: string) => world.homes.find((home) => home.key === key)!

/** Every project, by its id, with its home. */
const projectsOf = (world: World) =>
  new Map(world.homes.flatMap((home) => home.projects.map((project) => [project.id, { home, project }] as const)))

const tabOf = (project: LabProject, home: LabHome, labelled: boolean, said: World['said']): ProjectTab => ({
  id: project.id,
  name: refOf(project, home, labelled).name,
  seed: seedOf(project),
  ink: project.ink,
  running: home.standing === 'live' && project.running.length > 0,
  yours: home.standing === 'down' ? 0 : project.needs.filter((_, i) => said[`${project.id}:${i}`] === undefined).length,
})

const unanswered = (home: LabHome, said: World['said']) =>
  home.standing === 'down'
    ? 0
    : home.projects.reduce((sum, project) => sum + project.needs.filter((_, i) => said[`${project.id}:${i}`] === undefined).length, 0)

/** The window: its one bar, and the screen under it. */
function Frame({
  tabs,
  current,
  others,
  yours,
  act,
  start,
  end,
  homeName,
  children,
}: {
  tabs: readonly ProjectTab[]
  current: string | null
  others: readonly ProjectTab[]
  yours: number
  act: Acts
  /** Before the tabs: where a direction puts the home. */
  start?: ReactNode
  end?: ReactNode
  homeName?: string
  children: ReactNode
}) {
  return (
    <div className={l.window} data-lab-window="">
      <ProjectTabs
        tabs={tabs}
        current={current}
        yours={yours}
        others={others}
        onOpen={(id) => {
          const [home] = id.split(':')
          act.openProject(home!, id)
        }}
        onSelect={act.select}
        onClose={act.close}
        onNewProject={noop}
        lights="drawn"
        {...(onPc ? { controls: WINDOWS } : {})}
        end={<span className={l.end}>{end}</span>}
        {...(homeName === undefined ? {} : { text: { home: homeName } })}
      />
      {start !== undefined && (
        <Into selector="[data-lab-window] header > nav" where="before">
          {start}
        </Into>
      )}
      <div className={l.screen}>{children}</div>
    </div>
  )
}

/** A screen with its home's line over it, where its home is down or waking. */
function Lined({ line, children }: { line: ReactNode; children: ReactNode }) {
  return (
    <div className={l.lined}>
      {line !== null && <div className={l.lineRow}>{line}</div>}
      <div className={l.fill}>{children}</div>
    </div>
  )
}

/** Connect a home and Manage homes, the app's own, over the window. */
function Dialogs({ world, act, on }: Props & { on: string | null }) {
  const host: LabHost = {
    homes: world.homes,
    on,
    open: (home, project) => (project === undefined ? act.pick(home) : act.openProject(home, project)),
    connected: act.connected,
  }
  if (world.dialog === 'connect') return <ConnectDialog host={host} onClose={() => act.dialog(null)} />
  if (world.dialog === 'manage')
    return <ManageDialog host={host} onClose={() => act.dialog(null)} onConnect={() => act.dialog('connect')} />
  return null
}

/** Today's chip, where there's one home: the plug and its menu. */
function Today({ world, act }: Props) {
  return (
    <HomesMenu
      homes={world.homes}
      on="here"
      open={world.menu}
      onOpenChange={act.menu}
      onPick={() => act.menu(false)}
      onConnect={() => act.dialog('connect')}
      onManage={() => act.dialog('manage')}
      label="Computers"
      trigger={<PlugChip />}
    />
  )
}

/** The screen of the tab with the window, on one home: its Home, a project's board, or a new home's welcome. */
function OneHomeScreen({ world, act, home, current }: Props & { home: LabHome; current: string | null }) {
  const project = current === null ? undefined : home.projects.find((one) => one.id === current)
  const line = <DownLine home={home} />
  if (world.welcome === home.key) return <NewHomeWelcome home={home} />
  if (project !== undefined) return <ProjectScreen project={project} frozen={home.standing !== 'live'} line={line} />
  return (
    <Lined line={home.standing === 'live' ? null : line}>
      <HomeScreen
        homes={[home]}
        labelled={false}
        frozen={home.standing !== 'live'}
        answers={{ said: world.said, onAnswer: act.answer }}
        onOpen={act.openProject}
        onOpenProject={act.openProject}
        onNewProject={noop}
      />
    </Lined>
  )
}

// ── A · Switch the window ──────────────────────────────────────────────────

/** At the bar's start: the home the window is on, and its menu of homes; a violet dot where another home waits on you. */
function Switcher({ world, act }: Props) {
  const home = find(world, world.on)
  const elsewhere = world.homes.filter((one) => one.key !== home.key).reduce((sum, one) => sum + unanswered(one, world.said), 0)
  return (
    <span className={p.switcher}>
      <HomesMenu
        homes={world.homes}
        on={home.key}
        open={world.menu}
        onOpenChange={act.menu}
        onPick={act.pick}
        onReconnect={act.back}
        onConnect={() => act.dialog('connect')}
        onManage={() => act.dialog('manage')}
        align="start"
        trigger={
          <button
            type="button"
            className={`${h.chip} ${p.pill}`}
            data-down={home.standing === 'down' || undefined}
            aria-label={`${home.name}. Switch home, ${SWITCH_KEY}`}
            title={home.where}
          >
            <HomeGlyph home={home} size={13} />
            <span className={h.chipName}>{home.name}</span>
            {home.standing === 'down' && <span className={h.chipDown}>{home.kind === 'distro' ? 'Stopped' : 'Offline'}</span>}
            {home.standing === 'waking' && <span className={h.chipQuiet}>Waking…</span>}
            <Icon name="chevronD" size={12} className={p.chev} />
            {elsewhere > 0 && <span className={p.elsewhere} aria-label={`${elsewhere} waiting in other homes`} />}
          </button>
        }
      />
      {home.standing === 'down' && (
        <Button size="small" onClick={() => act.back(home.key)}>
          {backWords(home)}
        </Button>
      )}
    </span>
  )
}

export function WindowA({ world, act }: Props) {
  const many = world.homes.length > 1
  const home = find(world, world.on)
  const tabs = world.tabs[home.key]!
  const open = tabs.open.map((id) => home.projects.find((one) => one.id === id)!).filter(Boolean)
  return (
    <>
      <Frame
        tabs={open.map((project) => tabOf(project, home, false, world.said))}
        current={world.welcome === home.key ? null : tabs.current}
        others={home.projects.filter((one) => !tabs.open.includes(one.id)).map((one) => tabOf(one, home, false, world.said))}
        yours={unanswered(home, world.said)}
        act={act}
        {...(many ? { start: <Switcher world={world} act={act} /> } : { end: <Today world={world} act={act} /> })}
      >
        <OneHomeScreen world={world} act={act} home={home} current={tabs.current} />
      </Frame>
      <Dialogs world={world} act={act} on={home.key} />
    </>
  )
}

// ── B · Home is every home ─────────────────────────────────────────────────

/** Most homes shown on Home before the quiet ones fold into one. */
const SHOWN = 5

/** Over Home: every home, how it stands and what waits there; the window's own marked. Pressed, it takes the window. */
function HomesRow({ world, act }: Props) {
  const busy = (home: LabHome) =>
    home.key === world.on || home.standing !== 'live' || unanswered(home, world.said) > 0 || runningOf(home) > 0
  const shown = world.homes.length <= SHOWN ? world.homes : world.homes.filter(busy)
  const folded = world.homes.filter((home) => !shown.includes(home))
  return (
    <ul className={p.row} aria-label="Homes">
      {shown.map((home) => {
        const yours = unanswered(home, world.said)
        const running = runningOf(home)
        return (
          <li key={home.key}>
            <button
              type="button"
              className={p.card}
              aria-current={home.key === world.on || undefined}
              data-down={home.standing === 'down' || undefined}
              onClick={() => act.pick(home.key)}
              title={home.where}
            >
              <span className={p.cardGlyph}>
                <HomeGlyph home={home} size={15} />
              </span>
              <span className={p.cardWords}>
                <span className={p.cardName}>{home.name}</span>
                <span className={p.cardLine}>
                  {home.standing === 'down' ? (
                    <span className={p.down}>{downWords(home)}</span>
                  ) : home.standing === 'asleep' ? (
                    'Asleep'
                  ) : home.standing === 'waking' ? (
                    'Waking…'
                  ) : yours > 0 ? (
                    <>
                      <Yours n={yours} /> {yours === 1 ? 'needs you' : 'need you'}
                    </>
                  ) : running > 0 ? (
                    `${running} running`
                  ) : (
                    'Nothing running'
                  )}
                </span>
              </span>
              {home.key === world.on && <span className={p.cardHere}>This window</span>}
            </button>
          </li>
        )
      })}
      {folded.length > 0 && (
        <li>
          <button type="button" className={p.card} data-fold="" aria-label={`${folded.length} more homes`} onClick={() => act.menu(true)}>
            <span className={p.cardWords}>
              <span className={p.cardName}>{folded.length} more</span>
              <span className={p.cardLine}>Nothing going on</span>
            </span>
          </button>
        </li>
      )}
    </ul>
  )
}

export function WindowB({ world, act }: Props) {
  const many = world.homes.length > 1
  const home = find(world, world.on)
  const tabs = world.tabs[home.key]!
  const open = tabs.open.map((id) => home.projects.find((one) => one.id === id)!).filter(Boolean)
  const project = tabs.current === null ? undefined : home.projects.find((one) => one.id === tabs.current)
  const yours = world.homes.reduce((sum, one) => sum + unanswered(one, world.said), 0)
  const chip = many ? (
    <span className={h.chipRow}>
      <HomesMenu
        homes={world.homes}
        on={home.key}
        open={world.menu}
        onOpenChange={act.menu}
        onPick={act.pick}
        onReconnect={act.back}
        onConnect={() => act.dialog('connect')}
        onManage={() => act.dialog('manage')}
        trigger={<HomeChip home={home} />}
      />
      {home.standing === 'down' && (
        <Button size="small" onClick={() => act.back(home.key)}>
          {backWords(home)}
        </Button>
      )}
    </span>
  ) : (
    <Today world={world} act={act} />
  )
  return (
    <>
      <Frame
        tabs={open.map((one) => tabOf(one, home, false, world.said))}
        current={world.welcome === home.key ? null : tabs.current}
        others={home.projects.filter((one) => !tabs.open.includes(one.id)).map((one) => tabOf(one, home, false, world.said))}
        yours={yours}
        act={act}
        end={chip}
      >
        {world.welcome === home.key ? (
          <NewHomeWelcome home={home} />
        ) : project !== undefined ? (
          <ProjectScreen project={project} frozen={home.standing !== 'live'} line={<DownLine home={home} />} />
        ) : (
          <Lined line={many ? <HomesRow world={world} act={act} /> : null}>
            <HomeScreen
              homes={world.homes}
              labelled={many}
              answers={{ said: world.said, onAnswer: act.answer }}
              onOpen={act.openProject}
              onOpenProject={act.openProject}
              onNewProject={noop}
            />
          </Lined>
        )}
      </Frame>
      <Dialogs world={world} act={act} on={home.key} />
    </>
  )
}

// ── C · One window, every home ─────────────────────────────────────────────

export function WindowC({ world, act }: Props) {
  const many = world.homes.length > 1
  const tabs = world.tabs[ALL]!
  const all = projectsOf(world)
  const open = tabs.open.flatMap((id) => {
    const found = all.get(id)
    return found === undefined ? [] : [found]
  })
  const current = tabs.current === null ? undefined : all.get(tabs.current)
  const yours = world.homes.reduce((sum, one) => sum + unanswered(one, world.said), 0)
  const down = world.homes.filter((home) => home.standing === 'down' || home.standing === 'waking')
  const welcome = world.welcome === null ? undefined : find(world, world.welcome)
  // The same name on two homes is told apart by its home; otherwise a tab is its project's.
  const names = new Map<string, number>()
  for (const { project } of open) names.set(project.name, (names.get(project.name) ?? 0) + 1)
  const end = (
    <span className={h.chipRow}>
      {down.map((home) => (
        <span key={home.key} className={h.chipRow}>
          <HomeChip home={home} onClick={() => act.dialog('manage')} />
          {home.standing === 'down' && (
            <Button size="small" onClick={() => act.back(home.key)}>
              {backWords(home)}
            </Button>
          )}
        </span>
      ))}
      <HomesMenu
        homes={world.homes}
        on={null}
        open={world.menu}
        onOpenChange={act.menu}
        onPick={act.pick}
        onReconnect={act.back}
        onConnect={() => act.dialog('connect')}
        onManage={() => act.dialog('manage')}
        label="Computers"
        trigger={<PlugChip />}
      />
    </span>
  )
  return (
    <>
      <Frame
        tabs={open.map(({ home, project }) => tabOf(project, home, (names.get(project.name) ?? 0) > 1, world.said))}
        current={welcome === undefined ? tabs.current : null}
        others={[...all.values()]
          .filter(({ project }) => !tabs.open.includes(project.id))
          .map(({ home, project }) => tabOf(project, home, many, world.said))}
        yours={yours}
        act={act}
        end={end}
      >
        {welcome !== undefined ? (
          <NewHomeWelcome home={welcome} />
        ) : current !== undefined ? (
          <ProjectScreen
            project={current.project}
            frozen={current.home.standing !== 'live'}
            {...(many ? { where: <WhereChip home={current.home} /> } : {})}
            line={<DownLine home={current.home} />}
          />
        ) : (
          <Lined
            line={
              down.length === 0 ? null : (
                <div className={p.lines}>
                  {down.map((home) => (
                    <DownLine key={home.key} home={home} />
                  ))}
                </div>
              )
            }
          >
            <HomeScreen
              homes={world.homes}
              labelled={many}
              answers={{ said: world.said, onAnswer: act.answer }}
              onOpen={act.openProject}
              onOpenProject={act.openProject}
              onNewProject={noop}
            />
          </Lined>
        )}
      </Frame>
      <Dialogs world={world} act={act} on={null} />
    </>
  )
}

export function Window({ d, world, act }: Props & { d: DirectionKey }) {
  if (d === 'a') return <WindowA world={world} act={act} />
  if (d === 'b') return <WindowB world={world} act={act} />
  return <WindowC world={world} act={act} />
}
