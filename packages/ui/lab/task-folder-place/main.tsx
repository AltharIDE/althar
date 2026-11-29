import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '../../src/styles/global.css'

import { type ReactNode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'

import { Icon } from '../../src/foundations/Icon/Icon'
import { Button } from '../../src/primitives/Button/Button'
import { Choices } from '../../src/primitives/Choices/Choices'
import { Dialog } from '../../src/primitives/Dialog/Dialog'
import { Field } from '../../src/primitives/Field/Field'
import { LinkButton } from '../../src/primitives/LinkButton/LinkButton'
import { Problem } from '../../src/primitives/Problem/Problem'
import { Segmented } from '../../src/primitives/Segmented/Segmented'
import { AgentsAtOnce, KeepAwake, SettingGroup, SettingList, SettingRow, SettingSwitch } from '../../src/setup/Preferences/Preferences'
import { SettingsLayout } from '../../src/setup/SettingsLayout/SettingsLayout'
import { SettingsNav } from '../../src/setup/SettingsNav/SettingsNav'
import { type FinishedFolder, type FolderWait, type HeldFolder, TaskFolders } from '../../src/setup/TaskFolders/TaskFolders'
import l from './lab.module.css'

/*
 * Where task folders go, chosen in Settings: three directions on the real Work on this Mac page.
 *   A · One folder: a row naming the folder new tasks go in, with Change. Folders already made stay; the old place drains.
 *   B · Pick a disk: the disks as tiles, each with its free space, and a choice of what happens to folders already made.
 *   C · Places: every place that holds task folders, as a row each with its disk; one is where new tasks go.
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

/** Of folders already made: what can move now, and what waits. */
const idleOf = (held: Held) => held.count - held.running - held.open
const waitsOf = (held: Held) =>
  [held.running > 0 ? `${held.running} running` : null, held.open > 0 ? `${held.open} open in an editor` : null]
    .filter((x) => x !== null)
    .join(', ')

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

function Frame({ scenario, children, inline = false }: { scenario: Scenario; children: ReactNode; inline?: boolean }) {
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
            {inline && children}
            {inline && rest}
          </SettingList>
          {!inline && children}
          {!inline && <SettingList>{rest}</SettingList>}
        </>
      ) : (
        <SettingGroup title={home} note="The home: it keeps the projects and runs their tasks." headingLevel={2}>
          {inline ? (
            <SettingList>
              {children}
              {rest}
            </SettingList>
          ) : (
            <>
              {children}
              <SettingList>{rest}</SettingList>
            </>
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

/** A disk's free space, as a thin bar: used in ink, free in paper. */
function DiskBar({ place, missing = false }: { place: Place; missing?: boolean }) {
  const used = 1 - place.free / place.total
  return (
    <span className={l.bar} data-missing={missing} aria-hidden="true">
      <span className={l.barUsed} style={{ width: `${missing ? 0 : used * 100}%` }} data-low={!missing && place.free < 3 * A_FOLDER} />
    </span>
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

/* ── A · One folder ─────────────────────────────────────────────────────── */

function DirectionA({ scenario }: { scenario: Scenario }) {
  const [chosen, setChosen] = useState<PlaceId>(scenario.chosen)
  const [choosing, setChoosing] = useState(false)
  const [problem, setProblem] = useState(true)
  const place = placeIn(chosen, { ...scenario, chosen })
  const fallback = fallbackOf(scenario)
  const isDefault = chosen === fallback && !scenario.env
  const live = problem && chosen === scenario.chosen ? scenario : { ...scenario, problem: undefined }
  const pick = (id: PlaceId) => {
    setChosen(id)
    setProblem(false)
    setChoosing(false)
  }
  // Where folders made before are, once they aren't where new ones go: they stay, and go as their tasks finish.
  const left = (Object.entries(scenario.held) as [PlaceId, Held][]).filter(([id]) => id !== chosen)
  const where = scenario.home === undefined ? `${PLACES[chosen].disk}` : `${scenario.home}’s ${PLACES[chosen].disk}`
  return (
    <>
      <SettingRow
        title="Make task folders in"
        glyph={<Icon name="folder" size={15} />}
        note={
          <>
            <span className={l.mono}>{place.path}</span>
            <span className={l.quiet}>
              {' '}
              · {live.problem === 'missing' ? 'not connected' : `${where}, ${gb(place.free)} free`}
              {isDefault ? ' · the default' : ''}
            </span>
          </>
        }
        under={
          <div className={l.unders}>
            {scenario.env && (
              <p className={l.line}>
                Set by <code className={l.code}>ALTHAR_WORKTREES</code> where Althar starts. Remove it there to choose here.
              </p>
            )}
            {problemLine(live, place, () => pick(fallback))}
            {left.map(([id, held]) => (
              <p key={id} className={l.line}>
                {plural(held.count, 'folder')} made before stay in <span className={l.mono}>{PLACES[id].path}</span>, and go as their tasks
                finish. <LinkButton reveal>Show in Finder</LinkButton>
              </p>
            ))}
            {!isDefault && !scenario.env && live.problem === undefined && (
              <p className={l.line}>
                <LinkButton onClick={() => pick(fallback)}>Use the default, {PLACES[fallback].path}</LinkButton>
              </p>
            )}
          </div>
        }
      >
        {(ids) => (
          <span className={l.ctrl}>
            <LinkButton reveal>Show in Finder</LinkButton>
            <Button
              size="small"
              disabled={scenario.env}
              aria-labelledby={`${ids.labelledBy} a-change`}
              id="a-change"
              onClick={() => setChoosing(true)}
            >
              Change…
            </Button>
          </span>
        )}
      </SettingRow>
      {choosing && (
        <ChooseFolder {...(scenario.home === undefined ? {} : { home: scenario.home })} onPick={pick} onClose={() => setChoosing(false)} />
      )}
    </>
  )
}

/* ── B · Pick a disk ────────────────────────────────────────────────────── */

type Existing = 'stay' | 'move'

function DirectionB({ scenario }: { scenario: Scenario }) {
  const [chosen, setChosen] = useState<PlaceId>(scenario.chosen)
  const [existing, setExisting] = useState<Existing>('stay')
  const [moving, setMoving] = useState<{ from: PlaceId; to: PlaceId; idle: number; waits: string; done: boolean } | null>(null)
  const [choosing, setChoosing] = useState(false)
  const [problem, setProblem] = useState(true)
  const fallback = fallbackOf(scenario)
  const live = problem && chosen === scenario.chosen ? scenario : { ...scenario, problem: undefined }
  useEffect(() => {
    if (moving === null || moving.done) return
    const timer = window.setTimeout(() => setMoving({ ...moving, done: true }), 2600)
    return () => window.clearTimeout(timer)
  }, [moving])
  const choose = (id: PlaceId) => {
    const from = chosen
    setChosen(id)
    setProblem(false)
    setChoosing(false)
    const held = scenario.held[from]
    if (existing === 'move' && held !== undefined && id !== from)
      setMoving({ from, to: id, idle: idleOf(held), waits: waitsOf(held), done: false })
    else setMoving(null)
  }
  const ids: PlaceId[] = scenario.home !== undefined ? ['mini'] : scenario.env ? ['srv'] : ['mac', 'ssd', 'nas']
  const options = ids.map((id) => {
    const place = placeIn(id, scenario)
    const missing = scenario.problem === 'missing' && id === scenario.chosen && problem
    const what = place.kind === 'network' ? 'Network share' : place.kind === 'external' ? 'External disk' : (scenario.home ?? 'This Mac')
    return {
      value: id,
      title: place.disk,
      note: missing ? `${what} · not connected` : `${what} · ${gb(place.free)} free`,
      picture: <DiskBar place={place} missing={missing} />,
      disabled: scenario.env === true,
    }
  })
  const chosenPlace = placeIn(chosen, { ...scenario, chosen })
  return (
    <>
      <SettingGroup
        title="Where task folders go"
        note={
          <>
            New tasks’ folders go in <span className={l.mono}>{chosenPlace.path}</span>.
          </>
        }
        action={
          scenario.env ? undefined : (
            <Button size="small" variant="quiet" icon="folder" onClick={() => setChoosing(true)}>
              Another folder…
            </Button>
          )
        }
        headingLevel={scenario.home === undefined ? 2 : 3}
      >
        {scenario.env && (
          <p className={l.line}>
            Set by <code className={l.code}>ALTHAR_WORKTREES</code> where Althar starts. Remove it there to choose here.
          </p>
        )}
        <Choices label="Where task folders go" layout="stack" options={options} value={chosen} onChange={choose} />
        {problemLine(
          live,
          chosenPlace,
          () => choose(fallback),
          () => setChoosing(true),
        )}
        <SettingList>
          <SettingRow
            title="Folders already made"
            note={
              existing === 'stay'
                ? 'They stay where they are, and go as their tasks finish.'
                : 'Each moves once no agent runs in it and no editor has it open. Moving one takes a moment its task can’t run.'
            }
          >
            {() => (
              <Segmented
                label="Folders already made"
                value={existing}
                onChange={setExisting}
                options={[
                  { value: 'stay', label: 'Stay' },
                  { value: 'move', label: 'Move when idle' },
                ]}
              />
            )}
          </SettingRow>
        </SettingList>
        {moving !== null && (
          <output className={l.line}>
            {moving.done ? (
              <>
                Moved {plural(moving.idle, 'folder')} to {PLACES[moving.to].disk}.
              </>
            ) : (
              <>
                Moving {plural(moving.idle, 'folder')} to {PLACES[moving.to].disk}…
              </>
            )}
            {moving.waits !== '' && <> {moving.waits}: they move once idle.</>}
          </output>
        )}
      </SettingGroup>
      {choosing && (
        <ChooseFolder
          {...(scenario.home === undefined ? {} : { home: scenario.home })}
          onPick={choose}
          onClose={() => setChoosing(false)}
        />
      )}
    </>
  )
}

/* ── C · Places ─────────────────────────────────────────────────────────── */

function DirectionC({ scenario }: { scenario: Scenario }) {
  const [chosen, setChosen] = useState<PlaceId>(scenario.chosen)
  const [held, setHeld] = useState(scenario.held)
  const [extra, setExtra] = useState<PlaceId[]>([])
  const [choosing, setChoosing] = useState(false)
  const [problem, setProblem] = useState(true)
  const fallback = fallbackOf(scenario)
  const live = problem && chosen === scenario.chosen ? scenario : { ...scenario, problem: undefined }
  const make = (id: PlaceId) => {
    setChosen(id)
    setProblem(false)
    setChoosing(false)
    if (held[id] === undefined && !extra.includes(id)) setExtra([...extra, id])
  }
  /** Moves the idle folders of a place to where new tasks go, at once; those at work stay till they're idle. */
  const moveIdle = (from: PlaceId) => {
    const h = held[from]
    const to = held[chosen] ?? { count: 0, bytes: 0, running: 0, open: 0 }
    if (h === undefined) return
    const idle = idleOf(h)
    const share = (h.bytes / h.count) * idle
    const next = { ...held, [chosen]: { ...to, count: to.count + idle, bytes: to.bytes + share } }
    if (h.count - idle === 0) delete next[from]
    else next[from] = { count: h.count - idle, bytes: h.bytes - share, running: h.running, open: h.open }
    setHeld(next)
  }
  const shown = [
    chosen,
    ...(Object.keys(held) as PlaceId[]).filter((id) => id !== chosen),
    ...extra.filter((id) => id !== chosen && held[id] === undefined),
  ]
  const unique = [...new Set(shown)]
  return (
    <>
      <SettingGroup
        title="Task folders"
        note="Each task’s own copy of its repositories, where its agents work."
        action={
          scenario.env ? undefined : (
            <Button size="small" variant="quiet" icon="plus" onClick={() => setChoosing(true)}>
              Add a folder…
            </Button>
          )
        }
        headingLevel={scenario.home === undefined ? 2 : 3}
      >
        <SettingList>
          {unique.map((id) => {
            const place = placeIn(id, scenario)
            const h = held[id]
            const isNew = id === chosen
            const missing = live.problem === 'missing' && id === scenario.chosen
            const idle = h === undefined ? 0 : idleOf(h)
            return (
              <SettingRow
                key={id}
                title={place.path}
                className={l.placeRow}
                glyph={
                  <Icon
                    name={place.kind === 'network' ? 'globe' : id === 'mac' || id === 'mini' || id === 'srv' ? 'computer' : 'folder'}
                    size={15}
                  />
                }
                note={
                  <span className={l.placeNote}>
                    <DiskBar place={place} missing={missing} />
                    <span>
                      {missing ? `${place.disk} · not connected` : `${place.disk} · ${gb(place.free)} free`}
                      {h === undefined ? '' : ` · ${plural(h.count, 'folder')}, ${gb(h.bytes)}`}
                    </span>
                  </span>
                }
                under={
                  isNew ? (
                    <div className={l.unders}>
                      {scenario.env && (
                        <p className={l.line}>
                          Set by <code className={l.code}>ALTHAR_WORKTREES</code> where Althar starts.
                        </p>
                      )}
                      {problemLine(
                        live,
                        place,
                        () => make(fallback),
                        () => setChoosing(true),
                      )}
                    </div>
                  ) : h !== undefined && idle < h.count ? (
                    <p className={l.line}>{waitsOf(h)}: they stay till their tasks finish.</p>
                  ) : undefined
                }
              >
                {() =>
                  isNew ? (
                    <span className={l.here}>
                      <Icon name="check" size={12} /> New tasks go here
                    </span>
                  ) : (
                    <span className={l.ctrl}>
                      {h !== undefined && idle > 0 && (
                        <Button size="small" variant="quiet" onClick={() => moveIdle(id)}>
                          Move {idle} idle to {PLACES[chosen].disk}
                        </Button>
                      )}
                      {!scenario.env && (
                        <LinkButton reveal onClick={() => make(id)}>
                          Make new tasks here
                        </LinkButton>
                      )}
                    </span>
                  )
                }
              </SettingRow>
            )
          })}
        </SettingList>
      </SettingGroup>
      {choosing && (
        <ChooseFolder {...(scenario.home === undefined ? {} : { home: scenario.home })} onPick={make} onClose={() => setChoosing(false)} />
      )}
    </>
  )
}

/* ── The page and its switcher ──────────────────────────────────────────── */

type Dir = 'a' | 'b' | 'c'
const DIRS: Record<Dir, { name: string; line: string }> = {
  a: { name: 'One folder', line: 'A row with Change. Folders made before stay, and drain as tasks finish.' },
  b: { name: 'Pick a disk', line: 'The disks, each with its free space; folders already made stay, or move when idle.' },
  c: { name: 'Places', line: 'Every place that holds task folders; move a place’s idle ones by hand.' },
}
const PICKED: Dir = 'a'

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
      if (k === 'a' || k === 'b' || k === 'c') setDir(k)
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
        <Frame scenario={scenario} key={key} inline={dir === 'a'}>
          {dir === 'a' ? (
            <DirectionA scenario={scenario} />
          ) : dir === 'b' ? (
            <DirectionB scenario={scenario} />
          ) : (
            <DirectionC scenario={scenario} />
          )}
        </Frame>
      </div>
      <aside className={l.card} aria-label="This direction">
        <strong>
          {dir.toUpperCase()} · {DIRS[dir].name}
        </strong>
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
