import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '../../src/styles/global.css'

import { type ReactNode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'

import { Icon } from '../../src/foundations/Icon/Icon'
import { Button } from '../../src/primitives/Button/Button'
import { Dialog } from '../../src/primitives/Dialog/Dialog'
import { Field } from '../../src/primitives/Field/Field'
import { LinkButton } from '../../src/primitives/LinkButton/LinkButton'
import { Menu, MenuItem, MenuRadioGroup, MenuRadioItem, MenuSeparator } from '../../src/primitives/Menu/Menu'
import { Problem } from '../../src/primitives/Problem/Problem'
import { AgentsAtOnce, KeepAwake, SettingGroup, SettingList, SettingRow, SettingSwitch } from '../../src/setup/Preferences/Preferences'
import { SettingsLayout } from '../../src/setup/SettingsLayout/SettingsLayout'
import { SettingsNav } from '../../src/setup/SettingsNav/SettingsNav'
import { type FinishedFolder, type FolderWait, type HeldFolder, TaskFolders } from '../../src/setup/TaskFolders/TaskFolders'
import l from './lab.module.css'

/*
 * Where task folders go, chosen in Settings: three takes on direction A (one folder) on the real Work on this Mac page.
 *   A1 · Folder menu: one row, its control the folder itself, as a menu.
 *   A2 · Path well: the path written out in a well across the row, Change at its end.
 *   A3 · Heading: Task folders heads the clean-up row; where they are in its line, Change at its end.
 * States: today, moved, missing, full, slow, set by ALTHAR_WORKTREES, a home (another computer).
 * Keys: A B C switch, 1–7 a state, T light or dark. ?d=b&s=missing opens at one; ?still drops motion.
 */

const params = new URLSearchParams(location.search)
if (params.has('still'))
  document.head.insertAdjacentHTML('beforeend', '<style>*,*::before,*::after{animation:none!important;transition:none!important}</style>')
if (params.get('theme') === 'dark') document.documentElement.dataset.theme = 'dark'

const GB = 1024 ** 3
const gb = (bytes: number) => {
  const n = bytes / GB
  if (n >= 1000) return `${(n / 1000).toFixed(1)} TB`
  return `${n < 10 ? n.toFixed(1) : Math.round(n)} GB`
}

/* ── The places, and the states ─────────────────────────────────────────── */

type PlaceId = 'mac' | 'ssd' | 'nas' | 'srv' | 'mini'

interface Place {
  readonly id: PlaceId
  /** The disk, as Finder names it. */
  readonly disk: string
  readonly path: string
  readonly total: number
  readonly free: number
  readonly kind: 'internal' | 'external' | 'network'
}

const PLACES: Record<PlaceId, Place> = {
  mac: { id: 'mac', disk: 'Macintosh HD', path: '~/Althar', total: 460 * GB, free: 31 * GB, kind: 'internal' },
  ssd: { id: 'ssd', disk: 'Studio SSD', path: '/Volumes/Studio SSD/Althar', total: 1000 * GB, free: 612 * GB, kind: 'external' },
  nas: { id: 'nas', disk: 'team-share', path: '/Volumes/team-share/Althar', total: 4000 * GB, free: 2100 * GB, kind: 'network' },
  srv: { id: 'srv', disk: 'Macintosh HD', path: '/srv/althar-tasks', total: 460 * GB, free: 31 * GB, kind: 'internal' },
  mini: { id: 'mini', disk: 'nvme0n1', path: '/home/balazs/Althar', total: 2000 * GB, free: 1400 * GB, kind: 'internal' },
}

/** What a place holds of task folders. */
interface Held {
  readonly count: number
  readonly bytes: number
  /** An agent runs in it. */
  readonly running: number
  /** An editor or a terminal has it open. */
  readonly open: number
}

type StateId = 'today' | 'moved' | 'missing' | 'full' | 'slow' | 'env' | 'home'

interface Scenario {
  readonly label: string
  readonly chosen: PlaceId
  readonly held: Partial<Record<PlaceId, Held>>
  /** What is wrong with the chosen place, in this state. */
  readonly problem?: 'missing' | 'full' | 'slow'
  /** Set by ALTHAR_WORKTREES: the row can't change it. */
  readonly env?: boolean
  /** The window is on another computer's home: the folders are on its disk. */
  readonly home?: string
}

const STATES: Record<StateId, Scenario> = {
  today: { label: 'Today', chosen: 'mac', held: { mac: { count: 14, bytes: 38 * GB, running: 3, open: 1 } } },
  moved: {
    label: 'Moved',
    chosen: 'ssd',
    held: { ssd: { count: 4, bytes: 9 * GB, running: 2, open: 0 }, mac: { count: 11, bytes: 29 * GB, running: 1, open: 1 } },
  },
  missing: {
    label: 'Missing',
    chosen: 'ssd',
    problem: 'missing',
    held: { ssd: { count: 4, bytes: 9 * GB, running: 0, open: 0 }, mac: { count: 11, bytes: 29 * GB, running: 1, open: 1 } },
  },
  full: {
    label: 'Full disk',
    chosen: 'ssd',
    problem: 'full',
    held: { ssd: { count: 9, bytes: 21 * GB, running: 3, open: 0 }, mac: { count: 2, bytes: 5 * GB, running: 0, open: 0 } },
  },
  slow: {
    label: 'Slow disk',
    chosen: 'nas',
    problem: 'slow',
    held: { nas: { count: 3, bytes: 7 * GB, running: 1, open: 0 }, mac: { count: 11, bytes: 29 * GB, running: 1, open: 1 } },
  },
  env: { label: 'Set outside', chosen: 'srv', env: true, held: { srv: { count: 14, bytes: 38 * GB, running: 3, open: 1 } } },
  home: { label: 'A home', chosen: 'mini', home: 'studio-mini', held: { mini: { count: 14, bytes: 38 * GB, running: 3, open: 1 } } },
}
const STATE_IDS = Object.keys(STATES) as StateId[]

/** The chosen place's disk as it stands in this state: full is the SSD nearly out of space. */
const placeIn = (id: PlaceId, scenario: Scenario): Place =>
  scenario.problem === 'full' && id === scenario.chosen ? { ...PLACES[id], free: 1.2 * GB } : PLACES[id]

/** The default: where new tasks go with nothing chosen, and where they go meanwhile when the chosen place can't take them. */
const fallbackOf = (scenario: Scenario): PlaceId => (scenario.home === undefined ? 'mac' : 'mini')

/** A task's folder, about what one takes here: a fresh worktree, its setup's installs. */
const A_FOLDER = 2.3 * GB

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`

/* ── The frame: Settings › Work on this Mac, as the window has it ───────── */

const NAV = [
  [
    { id: 'accounts', title: 'Accounts', icon: 'use' },
    { id: 'agents', title: 'Agents', icon: 'agents' },
    { id: 'code-hosts', title: 'Code hosts', icon: 'branch' },
  ],
  [
    { id: 'tasks', title: 'Tasks', icon: 'work' },
    { id: 'pull-requests', title: 'Pull requests', icon: 'pr' },
    { id: 'computers', title: 'Computers', icon: 'computer' },
    { id: 'this-mac', title: 'Work on this Mac', icon: 'load' },
    { id: 'notifications', title: 'Notifications', icon: 'bell' },
    { id: 'appearance', title: 'Appearance', icon: 'theme' },
  ],
] as const

const GOES: ReadonlyArray<FinishedFolder> = [
  { id: 't1', title: 'CI on Windows: checks, unit tests and an e2e smoke', kind: 'merged', when: 'today', bytes: 2.4 * GB },
  { id: 't2', title: 'Research: what leads and the coordinator can’t do', kind: 'done', when: 'yesterday', bytes: 2.1 * GB },
  { id: 't3', title: 'Out of usage: say what happened, let me pick another', kind: 'merged', when: '2 days ago', bytes: 2.3 * GB },
]
const HELD: ReadonlyArray<HeldFolder> = [
  {
    id: 'h1',
    title: 'Make the coordinator’s notes searchable',
    kind: 'abandoned',
    when: '16 days ago',
    bytes: 2.3 * GB,
    why: 'unpushed',
    count: 4,
  },
]

function Frame({ scenario, children, inline = false }: { scenario: Scenario; children: (rest: ReactNode) => ReactNode; inline?: boolean }) {
  const [wait, setWait] = useState<FolderWait>('smart')
  const [awake, setAwake] = useState(true)
  const [battery, setBattery] = useState(false)
  const [atOnce, setAtOnce] = useState<number | null>(null)
  const [load, setLoad] = useState(true)
  const home = scenario.home
  const rest = (
    <TaskFolders
      wait={wait}
      onWait={setWait}
      disk={{ total: 460 * GB, used: 429 * GB }}
      goes={GOES}
      held={HELD}
      onCleanUp={() => {}}
      onRemove={() => {}}
    />
  )
  return (
    <SettingsLayout
      section={home === undefined ? 'this-mac' : 'computers'}
      title={home === undefined ? 'Work on this Mac' : 'Computers'}
      side={
        <SettingsNav
          label="Settings"
          groups={NAV.map((g) => [...g])}
          value={home === undefined ? 'this-mac' : 'computers'}
          onChange={() => {}}
        />
      }
    >
      {home === undefined ? (
        <>
          <SettingList>
            <KeepAwake on={awake} onChange={setAwake} onBattery={battery} onBatteryChange={setBattery} />
            <AgentsAtOnce
              count={atOnce ?? 4}
              own={atOnce !== null}
              machine={{ count: 4, memory: 32, cores: 10 }}
              most={12}
              onChange={setAtOnce}
            />
            <SettingSwitch
              title="Show this Mac’s load in the bar"
              glyph={<Icon name="load" size={15} />}
              checked={load}
              onChange={setLoad}
            />
            {inline && children(null)}
            {inline && rest}
          </SettingList>
          {!inline && children(rest)}
        </>
      ) : (
        <SettingGroup title={home} note="The home: it keeps the projects and runs their tasks." headingLevel={2}>
          {inline ? (
            <SettingList>
              {children(null)}
              {rest}
            </SettingList>
          ) : (
            children(rest)
          )}
        </SettingGroup>
      )}
    </SettingsLayout>
  )
}

/* ── Choosing a folder: the system's picker, or a path on the home ──────── */

interface Pick {
  readonly label: string
  readonly place?: PlaceId
  /** Why Althar won't take it. */
  readonly refused?: string
}

const PICKS: ReadonlyArray<Pick> = [
  { label: '/Volumes/Studio SSD', place: 'ssd' },
  { label: '/Volumes/team-share', place: 'nas' },
  { label: '~/Projects/althar', refused: '~/Projects/althar is a checkout of a repository. Choose a folder outside it.' },
  { label: '~', place: 'mac' },
]

/**
 * Stands in for the system's folder picker, whose message line says what Althar does with the folder; on a home, a path on
 * it, checked there. A refusal is the answer to this pick, in red, and goes with the next.
 */
function ChooseFolder({ home, onPick, onClose }: { home?: string; onPick: (id: PlaceId) => void; onClose: () => void }) {
  const [refused, setRefused] = useState<string | null>(null)
  const [typed, setTyped] = useState('/home/balazs')
  if (home !== undefined)
    return (
      <Dialog
        title={`A folder on ${home}`}
        description="Althar makes a folder named Althar in it."
        onClose={onClose}
        onSubmit={() => {
          if (typed.trim() === '/') setRefused('That’s the whole disk. Choose a folder in it.')
          else onPick('mini')
        }}
        actions={
          <>
            <Button variant="quiet" onClick={onClose}>
              Cancel
            </Button>
            <Button variant="signal" type="submit">
              Use this folder
            </Button>
          </>
        }
        width={460}
      >
        <Field
          value={typed}
          onChange={(e) => setTyped(e.target.value)}
          aria-label={`A folder on ${home}`}
          className={l.mono}
          invalid={refused !== null}
        />
        {refused !== null && <Problem size="small">{refused}</Problem>}
      </Dialog>
    )
  return (
    <Dialog
      title="Choose a folder"
      description="Stands in for the system’s folder picker. Its message: “Althar makes a folder named Althar in the one you choose.”"
      onClose={onClose}
      width={460}
      actions={
        <Button variant="quiet" onClick={onClose}>
          Cancel
        </Button>
      }
    >
      <ul className={l.picks}>
        {PICKS.map((pick) => (
          <li key={pick.label}>
            <button
              type="button"
              className={l.pickRow}
              onClick={() => (pick.place === undefined ? setRefused(pick.refused ?? null) : onPick(pick.place))}
            >
              <Icon name="folder" size={14} />
              <span className={l.mono}>{pick.label}</span>
            </button>
          </li>
        ))}
      </ul>
      {refused !== null && <Problem size="small">{refused}</Problem>}
    </Dialog>
  )
}

/* ── Shared bits ─────────────────────────────────────────────────────────── */

/** A lasting state of the setting, short of an error: warm, with what to do beside it. Not announced on load. */
function Warn({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <p className={l.warn}>
      <Icon name="problem" size={13} className={l.warnMark} />
      <span>{children}</span>
      {action !== undefined && <span className={l.warnAction}>{action}</span>}
    </p>
  )
}

/** What's wrong with where new tasks go, in words, and the way out. */
function problemLine(scenario: Scenario, chosen: Place, onDefault: () => void, onChange?: () => void): ReactNode {
  const change = onChange === undefined ? null : <LinkButton onClick={onChange}>Change…</LinkButton>
  const fallback = PLACES[fallbackOf(scenario)]
  const waiting = scenario.held[chosen.id]?.count ?? 0
  switch (scenario.problem) {
    case 'missing':
      return (
        <Warn
          action={
            <>
              <Button size="small" onClick={onDefault}>
                Use {fallback.path}
              </Button>
              {change}
            </>
          }
        >
          {chosen.disk} isn’t connected. New tasks go in {fallback.path} until it is; its {plural(waiting, 'task')} wait for it.
        </Warn>
      )
    case 'full':
      return (
        <Warn
          action={
            <>
              <Button size="small">Clean up</Button>
              {change}
            </>
          }
        >
          {chosen.disk} has {gb(chosen.free)} free, and a task’s folder here takes about {gb(A_FOLDER)}. New tasks go in {fallback.path}{' '}
          until there’s room.
        </Warn>
      )
    case 'slow':
      return (
        <Warn action={change ?? undefined}>
          {chosen.disk} is a network share: a task’s folder took 48 s to make there, 6 s on {PLACES.mac.disk}, and agents wait on git as
          they work.
        </Warn>
      )
    default:
      return null
  }
}

/* ── Three takes on A · One folder ──────────────────────────────────────── */

/** What every take holds: the folder chosen, the picker open, and whether the state's problem still stands. */
function useFolder(scenario: Scenario) {
  const [chosen, setChosen] = useState<PlaceId>(scenario.chosen)
  const [choosing, setChoosing] = useState(false)
  const [problem, setProblem] = useState(true)
  const fallback = fallbackOf(scenario)
  const pick = (id: PlaceId) => {
    setChosen(id)
    setProblem(false)
    setChoosing(false)
  }
  const live = problem && chosen === scenario.chosen ? scenario : { ...scenario, problem: undefined }
  const place = placeIn(chosen, { ...scenario, chosen })
  const isDefault = chosen === fallback && !scenario.env
  // Where folders made before are, once they aren't where new ones go: they stay, and go as their tasks finish.
  const left = (Object.entries(scenario.held) as [PlaceId, Held][]).filter(([id]) => id !== chosen)
  const free = live.problem === 'missing' ? 'not connected' : `${gb(place.free)} free`
  const picker = choosing ? (
    <ChooseFolder {...(scenario.home === undefined ? {} : { home: scenario.home })} onPick={pick} onClose={() => setChoosing(false)} />
  ) : null
  return { chosen, place, fallback, isDefault, live, left, free, pick, choose: () => setChoosing(true), picker }
}

type Folder = ReturnType<typeof useFolder>

/** What goes under, only where there's something to say: set outside, a problem, folders left behind. */
function Lines({ scenario, f, change = false }: { scenario: Scenario; f: Folder; change?: boolean }) {
  return (
    <div className={l.unders}>
      {scenario.env && (
        <p className={l.line}>
          Set by <code className={l.code}>ALTHAR_WORKTREES</code> where Althar starts.
        </p>
      )}
      {problemLine(f.live, f.place, () => f.pick(f.fallback), change ? f.choose : undefined)}
      {f.left.map(([id, held]) => (
        <p key={id} className={l.line}>
          {plural(held.count, 'earlier folder')} stay in <span className={l.mono}>{PLACES[id].path}</span> till their tasks finish.
        </p>
      ))}
    </div>
  )
}

/** The folder as a menu, the way a Mac's own settings choose one: the folder, the default, another, and Show. */
function FolderMenu({
  scenario,
  f,
  quiet = false,
  face,
  fix,
  tone,
}: {
  scenario: Scenario
  f: Folder
  quiet?: boolean
  /** What the button shows in place of the folder's name. */
  face?: ReactNode
  /** The way out of a problem, first in the menu. */
  fix?: ReactNode
  tone?: 'warm'
}) {
  const name = f.place.path.split('/').filter(Boolean).at(-2) ?? f.place.path
  const options: PlaceId[] = [...new Set([f.chosen, f.fallback])]
  return (
    <Menu
      label="Task folders"
      align="end"
      width={320}
      trigger={
        <button type="button" className={quiet ? l.menuQuiet : l.menuButton} data-tone={tone} disabled={scenario.env} title={f.place.path}>
          {face ?? (
            <>
              <Icon name="folder" size={14} />
              <span className={l.menuName}>{quiet ? 'Change' : f.chosen === f.fallback ? '~/Althar' : `${name} › Althar`}</span>
            </>
          )}
          <Icon name="chevronD" size={12} className={l.quiet} />
        </button>
      }
    >
      {fix}
      <MenuRadioGroup label="New tasks’ folders go in" value={f.chosen} onChange={(v) => f.pick(v as PlaceId)}>
        {options.map((id) => (
          <MenuRadioItem key={id} value={id} hint={id === f.fallback ? 'Default' : undefined}>
            <span className={l.mono}>{PLACES[id].path}</span>
          </MenuRadioItem>
        ))}
      </MenuRadioGroup>
      <MenuSeparator />
      <MenuItem icon="folder" onSelect={f.choose}>
        Choose another folder…
      </MenuItem>
      <MenuItem icon="external" onSelect={() => {}}>
        Show in Finder
      </MenuItem>
    </Menu>
  )
}

/** A1 · The folder menu: one row, its control the folder itself; the path and free space in its line. */
function TakeMenu({ scenario }: { scenario: Scenario }) {
  const f = useFolder(scenario)
  return (
    <>
      <SettingRow
        title="Task folders"
        glyph={<Icon name="folder" size={15} />}
        note={
          <>
            <span className={l.mono}>{f.place.path}</span> · {f.free}
          </>
        }
        under={<Lines scenario={scenario} f={f} />}
      >
        {() => <FolderMenu scenario={scenario} f={f} />}
      </SettingRow>
      {f.picker}
    </>
  )
}

/** A problem in a sentence, for the takes that keep the control quiet: what happens meanwhile, no buttons. */
function shortProblem(f: Folder): string | null {
  const back = PLACES[f.fallback].path
  switch (f.live.problem) {
    case 'missing':
      return `${f.place.disk} isn’t connected, so new tasks go in ${back} for now.`
    case 'full':
      return `${f.place.disk} has ${gb(f.place.free)} left, so new tasks go in ${back} for now.`
    case 'slow':
      return `${f.place.disk} is a network share: tasks there are slower to start and to work in.`
    default:
      return null
  }
}

/** Folders made before, said briefly: where they stay. */
function leftWords(f: Folder, words: (held: Held, place: Place) => ReactNode) {
  return f.left.map(([id, held]) => (
    <p key={id} className={l.line}>
      {words(held, PLACES[id])}
    </p>
  ))
}

/** A4 · Plain words: no path at rest. The disk and its space in the line; the folder's name on the button; the path on hover and in the menu. */
function TakeWords({ scenario }: { scenario: Scenario }) {
  const f = useFolder(scenario)
  const problem = shortProblem(f)
  const on = scenario.home === undefined ? f.place.disk : `${scenario.home}’s disk`
  return (
    <>
      <SettingRow
        title="Task folders"
        glyph={<Icon name="folder" size={15} />}
        note={f.live.problem === 'missing' ? `On ${f.place.disk}, which isn’t connected` : `On ${on}, ${gb(f.place.free)} free`}
        under={
          problem !== null || f.left.length > 0 || scenario.env ? (
            <div className={l.unders}>
              {scenario.env && (
                <p className={l.line}>
                  Set by <code className={l.code}>ALTHAR_WORKTREES</code>.
                </p>
              )}
              {problem !== null && <Warn>{problem}</Warn>}
              {leftWords(f, (held, place) => `${plural(held.count, 'earlier folder')} stay on ${place.disk} till their tasks finish.`)}
            </div>
          ) : undefined
        }
      >
        {() => (
          <FolderMenu
            scenario={scenario}
            f={f}
            face={
              <>
                <Icon name="folder" size={14} />
                <span className={l.menuName}>Althar</span>
              </>
            }
          />
        )}
      </SettingRow>
      {f.picker}
    </>
  )
}

/** A5 · The disk in the control: its name and how full it is, as a small bar, on the button; the path in the line. */
function TakeDisk({ scenario }: { scenario: Scenario }) {
  const f = useFolder(scenario)
  const problem = shortProblem(f)
  const missing = f.live.problem === 'missing'
  const used = missing ? 0 : 1 - f.place.free / f.place.total
  return (
    <>
      <SettingRow
        title="Task folders"
        glyph={<Icon name="folder" size={15} />}
        note={<span className={l.mono}>{f.place.path}</span>}
        under={
          problem !== null || f.left.length > 0 || scenario.env ? (
            <div className={l.unders}>
              {scenario.env && (
                <p className={l.line}>
                  Set by <code className={l.code}>ALTHAR_WORKTREES</code>.
                </p>
              )}
              {problem !== null && <Warn>{problem}</Warn>}
              {leftWords(f, (held, place) => (
                <>
                  {plural(held.count, 'earlier folder')} stay in <span className={l.mono}>{place.path}</span> till their tasks finish.
                </>
              ))}
            </div>
          ) : undefined
        }
      >
        {() => (
          <FolderMenu
            scenario={scenario}
            f={f}
            {...(f.live.problem === undefined ? {} : { tone: 'warm' as const })}
            face={
              <>
                <span className={l.diskName}>{scenario.home === undefined ? f.place.disk : scenario.home}</span>
                <span className={l.meter} data-missing={missing} aria-hidden="true">
                  <span style={{ width: `${used * 100}%` }} data-low={!missing && f.place.free < 3 * A_FOLDER} />
                </span>
                <span className={l.diskFree}>{missing ? 'Not connected' : `${gb(f.place.free)} free`}</span>
              </>
            }
          />
        )}
      </SettingRow>
      {f.picker}
    </>
  )
}

/** A6 · Trouble on the control: at rest A1, quieter; a problem marks the button itself, and its fix leads the menu. */
function TakeTrouble({ scenario }: { scenario: Scenario }) {
  const f = useFolder(scenario)
  const problem = shortProblem(f)
  const name = f.place.path.split('/').filter(Boolean).at(-2) ?? f.place.path
  const label = f.chosen === f.fallback ? '~/Althar' : `${name} › Althar`
  const state =
    f.live.problem === 'missing' ? 'Not connected' : f.live.problem === 'full' ? 'Almost full' : f.live.problem === 'slow' ? 'Slow' : null
  const back = PLACES[f.fallback].path
  return (
    <>
      <SettingRow
        title="Task folders"
        glyph={<Icon name="folder" size={15} />}
        note={
          <>
            {problem ?? (
              <>
                <span className={l.mono}>{f.place.path}</span> · {f.free}
              </>
            )}
            {f.left.map(([id, held]) => (
              <span key={id} className={l.noteLine}>
                {plural(held.count, 'earlier folder')} stay in <span className={l.mono}>{PLACES[id].path}</span> till their tasks finish.
              </span>
            ))}
            {scenario.env && (
              <span className={l.noteLine}>
                Set by <code className={l.code}>ALTHAR_WORKTREES</code>.
              </span>
            )}
          </>
        }
      >
        {() => (
          <FolderMenu
            scenario={scenario}
            f={f}
            {...(state === null ? {} : { tone: 'warm' as const })}
            face={
              <>
                <Icon name={state === null ? 'folder' : 'problem'} size={14} className={state === null ? undefined : l.warnMark} />
                <span className={l.menuName}>{state === null ? label : `${label} · ${state}`}</span>
              </>
            }
            fix={
              f.live.problem === 'missing' || f.live.problem === 'full' ? (
                <>
                  <MenuItem icon="arrow" onSelect={() => f.pick(f.fallback)}>
                    Use {back} instead
                  </MenuItem>
                  {f.live.problem === 'full' && (
                    <MenuItem icon="remove" onSelect={() => {}}>
                      Clean up finished tasks’ folders
                    </MenuItem>
                  )}
                  <MenuSeparator />
                </>
              ) : undefined
            }
          />
        )}
      </SettingRow>
      {f.picker}
    </>
  )
}

/* ── The page and its switcher ──────────────────────────────────────────── */

type Dir = 'a' | 'b' | 'c' | 'd'
const DIRS: Record<Dir, { name: string; line: string }> = {
  a: { name: 'A1 Folder menu', line: 'Last round’s pick, for comparison: the path and space in the line, the folder as a menu.' },
  b: {
    name: 'A4 Plain words',
    line: 'No path at rest: the disk and its space in words, the folder’s name on the button, the path on hover and in the menu.',
  },
  c: {
    name: 'A5 Disk on the button',
    line: 'The button is the disk: its name, a small bar of how full it is, its free space. The path in the line.',
  },
  d: {
    name: 'A6 Trouble on the button',
    line: 'A1 at rest; a problem marks the button and takes the line, and its fix leads the menu. Nothing else under the row.',
  },
}
const PICKED: Dir = 'd'

function Lab() {
  const [dir, setDir] = useState<Dir>((params.get('d') as Dir) ?? 'a')
  const [state, setState] = useState<StateId>((params.get('s') as StateId) ?? 'today')
  const [dark, setDark] = useState(params.get('theme') === 'dark')
  useEffect(() => {
    document.documentElement.dataset.theme = dark ? 'dark' : 'light'
  }, [dark])
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey || (e.target as HTMLElement).closest('input, textarea, [role=dialog]')) return
      const k = e.key.toLowerCase()
      if (k === 'a' || k === 'b' || k === 'c' || k === 'd') setDir(k)
      else if (k === 't') setDark((d) => !d)
      else if (/^[1-7]$/.test(k)) setState(STATE_IDS[Number(k) - 1] ?? 'today')
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  const scenario = STATES[state]
  const key = `${dir}-${state}`
  return (
    <div className={l.page}>
      <div className={l.stage}>
        <Frame scenario={scenario} key={key} inline>
          {() =>
            dir === 'a' ? (
              <TakeMenu scenario={scenario} />
            ) : dir === 'b' ? (
              <TakeWords scenario={scenario} />
            ) : dir === 'c' ? (
              <TakeDisk scenario={scenario} />
            ) : (
              <TakeTrouble scenario={scenario} />
            )
          }
        </Frame>
      </div>
      <aside className={l.card} aria-label="This direction">
        <strong>{DIRS[dir].name}</strong>
        {dir === PICKED && <span className={l.pickedTag}>Lead’s pick</span>}
        <span className={l.cardLine}>{DIRS[dir].line}</span>
      </aside>
      <nav className={l.switcher} aria-label="Prototype">
        {(Object.keys(DIRS) as Dir[]).map((d) => (
          <button key={d} type="button" className={l.pick} aria-pressed={dir === d} onClick={() => setDir(d)}>
            <span className={l.key}>{d.toUpperCase()}</span>
            {DIRS[d].name}
          </button>
        ))}
        <span className={l.gap} />
        {STATE_IDS.map((id, i) => (
          <button key={id} type="button" className={l.pick} aria-pressed={state === id} onClick={() => setState(id)}>
            <span className={l.key}>{i + 1}</span>
            {STATES[id].label}
          </button>
        ))}
        <span className={l.gap} />
        <button type="button" className={l.pick} onClick={() => setDark((d) => !d)}>
          <span className={l.key}>T</span>
          {dark ? 'Dark' : 'Light'}
        </button>
      </nav>
    </div>
  )
}

createRoot(document.getElementById('root') as HTMLElement).render(<Lab />)
