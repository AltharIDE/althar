import { Icon, type IconName } from '@althar/ui'
import type { ReactNode } from 'react'

import { Agent } from '../../content/agents'
import { cx } from '../../lib/cx'
import { AgentMark } from '../../shared/AgentMark'
import s from './Drawings.module.css'

/*
 * The docs' drawings of how Althar's parts fit: drawn in the page's own
 * type and the kit's icons, the agents in their own marks, so they stay
 * sharp and read at the column's size. Cobalt is Althar's own part, the
 * home; a dashed edge is what isn't built yet. On a phone each lays its
 * parts down the page.
 */

export type Drawing = 'pieces' | 'one-computer' | 'away' | 'worker' | 'cloud'

export function DrawingOf({ name }: { name: Drawing }) {
  switch (name) {
    case 'pieces':
      return <Pieces />
    case 'one-computer':
      return <OneComputer />
    case 'away':
      return <Away />
    case 'worker':
      return <WorkerTrip />
    case 'cloud':
      return <Cloud />
  }
}

function Agents() {
  return (
    <span className={s.agents} aria-label="Claude Code, Codex, OpenCode">
      {[Agent.Claude, Agent.Codex, Agent.OpenCode].map((a) => (
        <span key={a} className={s.agent}>
          <AgentMark agent={a} size={13} />
        </span>
      ))}
    </span>
  )
}

function Box({
  icon,
  title,
  sub,
  later,
  children,
  tone,
}: {
  icon: IconName
  title: string
  sub?: string
  later?: string
  children?: ReactNode
  tone?: 'home'
}) {
  return (
    <div className={cx(s.box, later && s.later, tone === 'home' && s.homeBox)}>
      <div className={s.boxHead}>
        <span className={s.boxIcon}>
          <Icon name={icon} size={15} />
        </span>
        <b>{title}</b>
      </div>
      {sub && <p className={s.sub}>{sub}</p>}
      {later && (
        <p className={s.sub}>
          <span className={s.when}>{later}</span>
        </p>
      )}
      {children}
    </div>
  )
}

/** A link between two rows: a line down with a head at each end, and what goes along it. */
function Wire({ label }: { label: string }) {
  return (
    <div className={s.wire} aria-hidden="true">
      <span className={s.line} />
      <span className={s.wireLabel}>{label}</span>
    </div>
  )
}

/** The three parts, top to bottom: where you look, the home (with the code hosts it works with), and where work runs. */
function Pieces() {
  return (
    <div
      className={s.pieces}
      role="img"
      aria-label="Where you look (the desktop app, the command line, and a phone app being built) connects to the home, which holds projects, history, the coordinator and what needs you, and works with code hosts and trackers. The home hands tasks to where work runs: this computer, or Linux workers, each running the agents, and the results come back."
    >
      <p className={s.rowHead}>Where you look</p>
      <div className={s.row3}>
        <Box icon="computer" title="Desktop app" sub="macOS, Windows, Linux" />
        <Box icon="terminal" title="Command line" sub="althar-host" />
        <Box icon="phone" title="Phone app" later="Being built" />
      </div>
      <Wire label="shows you everything · you answer and ask" />
      <p className={s.rowHead}>The home</p>
      <div className={s.homeRow}>
        <Box icon="house" title="Home" sub="This computer, or a server of yours" tone="home">
          <ul className={s.holds}>
            <li>Projects and their history</li>
            <li>The coordinator, always on</li>
            <li>Scheduling</li>
            <li>What needs you</li>
          </ul>
        </Box>
        <span className={s.side} aria-hidden="true" />
        <Box icon="branch" title="Code hosts and trackers" sub="GitHub, GitLab, Bitbucket, Linear, Jira" />
      </div>
      <Wire label="hands out tasks · commits and results come back" />
      <p className={s.rowHead}>Where work runs</p>
      <div className={s.row2}>
        <Box icon="computer" title="This computer" sub="Worktrees side by side">
          <Agents />
        </Box>
        <Box icon="worker" title="Linux workers" sub="One task at a time each">
          <Agents />
        </Box>
      </div>
    </div>
  )
}

/** Out of the box: all three parts on one computer. */
function OneComputer() {
  const layers: readonly { icon: IconName; title: string; sub: string; home?: boolean; agents?: boolean }[] = [
    { icon: 'computer', title: 'The window', sub: 'Where you look and answer' },
    { icon: 'house', title: 'The home', sub: 'A process of its own, beside the window', home: true },
    { icon: 'folder', title: 'The agents, in worktrees', sub: 'Each task in a folder of its own', agents: true },
  ]
  return (
    <div
      className={s.machine}
      role="img"
      aria-label="On one computer: the window, the home in a process of its own beside it, and the agents in worktrees."
    >
      <p className={s.machineHead}>
        <Icon name="computer" size={15} />
        This computer
      </p>
      <div className={s.layers}>
        {layers.map((l) => (
          <div key={l.title} className={cx(s.layer, l.home && s.layerHome)}>
            <span className={s.boxIcon}>
              <Icon name={l.icon} size={15} />
            </span>
            <span className={s.layerText}>
              <b>{l.title}</b>
              <span>{l.sub}</span>
            </span>
            {l.agents && <Agents />}
          </div>
        ))}
      </div>
      <p className={s.machineFoot}>No account, no relay, no other machine.</p>
    </div>
  )
}

/** What happens to the work while the laptop sleeps, with the home on it and on a server. */
function Away() {
  const rows = [
    {
      name: 'Home on your laptop',
      segments: [
        { w: 34, kind: 'run', label: 'Working' },
        { w: 32, kind: 'wait', label: 'Waits' },
        { w: 34, kind: 'run', label: 'Carries on' },
      ],
    },
    { name: 'Home on a server', segments: [{ w: 100, kind: 'run', label: 'Working the whole time' }] },
  ] as const
  return (
    <div
      className={s.away}
      role="img"
      aria-label="With the home on your laptop, work waits while the laptop sleeps. With the home on a server, work carries on, and the window catches up when you open it."
    >
      <div className={s.lid}>
        <span style={{ width: '34%' }} />
        <span className={s.asleep} style={{ width: '32%' }}>
          Laptop asleep
        </span>
        <span style={{ width: '34%' }} />
      </div>
      {rows.map((row) => (
        <div key={row.name} className={s.track}>
          <p>{row.name}</p>
          <div className={s.bar}>
            {row.segments.map((seg) => (
              <span key={seg.label} className={cx(s.seg, seg.kind === 'wait' ? s.wait : s.run)} style={{ width: `${seg.w}%` }}>
                {seg.label}
              </span>
            ))}
          </div>
        </div>
      ))}
      <div className={s.marks}>
        <span style={{ left: '34%' }}>You close the lid</span>
        <span style={{ left: '66%' }}>You open it: the window catches up</span>
      </div>
    </div>
  )
}

/** A task's trip to a worker and back. */
function WorkerTrip() {
  const legs = [
    { no: 1, dir: 'out', text: 'The home hands it a task' },
    { no: 2, dir: 'there', text: 'It checks out the code, runs the setup and the lead' },
    { no: 3, dir: 'back', text: 'Commits and results come back; the review runs at the home' },
  ] as const
  return (
    <div
      className={s.trip}
      role="img"
      aria-label="The home hands a worker a task; the worker checks out the code and runs the setup and the lead; commits and results come back, and the review runs at the home. The home signs the worker's key, and refuses any other."
    >
      <Box icon="house" title="Home" sub="Keeps the conversation and answers permissions" tone="home" />
      <ol className={s.legs}>
        {legs.map((l) => (
          <li key={l.no} className={s[l.dir]}>
            <span className={s.legNo}>{l.no}</span>
            <span>{l.text}</span>
          </li>
        ))}
      </ol>
      <Box icon="worker" title="Linux worker" sub="Its own user, key and sandbox">
        <Agents />
      </Box>
      <p className={s.trust}>
        <Icon name="lock" size={14} />
        The home signs the worker’s own key, and refuses a connection without it.
      </p>
    </div>
  )
}

/** Where each part can run: today, being built, and with Althar Cloud later. */
function Cloud() {
  const cols = ['Today', 'Being built', 'Later, with Althar Cloud'] as const
  const rows: readonly { name: string; cells: readonly (readonly { icon: IconName; text: string }[])[] }[] = [
    {
      name: 'Where projects live',
      cells: [
        [
          { icon: 'computer', text: 'This computer' },
          { icon: 'house', text: 'Your Linux home' },
        ],
        [],
        [{ icon: 'cloud', text: 'Homes Althar hosts' }],
      ],
    },
    {
      name: 'Where work runs',
      cells: [
        [
          { icon: 'computer', text: 'This computer' },
          { icon: 'worker', text: 'Your Linux workers' },
        ],
        [],
        [{ icon: 'cloud', text: 'Althar’s machines' }],
      ],
    },
    {
      name: 'Where you look',
      cells: [[{ icon: 'computer', text: 'Desktop app' }], [{ icon: 'phone', text: 'Phone app' }], [{ icon: 'globe', text: 'The web' }]],
    },
    { name: 'Who works on it', cells: [[{ icon: 'agents', text: 'You' }], [], [{ icon: 'agents', text: 'Your team' }]] },
  ]
  return (
    <div
      className={s.cloud}
      role="img"
      aria-label="Today, projects live and work runs on this computer or your own Linux machines, seen from the desktop app. A phone app is being built. Later, Althar Cloud adds homes it hosts, its own machines for work, the web, and teams."
    >
      <div className={s.cloudGrid}>
        <span />
        {cols.map((c, i) => (
          <p key={c} className={cx(s.cloudHead, i === 2 && s.cloudLater)}>
            {i === 2 && <Icon name="cloud" size={14} />}
            {c}
          </p>
        ))}
        {rows.map((row) => (
          <div key={row.name} className={s.cloudRow}>
            <p className={s.rowName}>{row.name}</p>
            {row.cells.map((cell, i) => (
              <div key={i} className={s.cell} data-col={cols[i]}>
                {cell.map((c) => (
                  <span key={c.text} className={cx(s.chip, i === 1 && s.chipBuilding, i === 2 && s.chipLater)}>
                    <Icon name={c.icon} size={13} />
                    {c.text}
                  </span>
                ))}
              </div>
            ))}
          </div>
        ))}
      </div>
    </div>
  )
}
