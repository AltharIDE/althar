import { CopyButton } from '@althar/ui/primitives'
import { Fragment, type ReactNode } from 'react'

import { Agent, AGENTS } from '../../content/agents'
import { INSTALL, LINKS } from '../../content/facts'
import { cx } from '../../lib/cx'
import { AgentMark } from '../../shared/AgentMark'
import { type Os, OsMark } from '../../shared/OsMark'
import f from './Foot.module.css'

/*
 * PROTOTYPE (heroLab), round three: B is the hero, and these are four ways
 * for its foot, under the roles, to say where Althar runs, which agents it
 * runs and how to install it. The lab's bar swaps them (1 to 4).
 */

export const FEET = [
  { id: '1', name: 'Row', note: 'One hairline row: where it runs, the agents as marks, the install command' },
  { id: '2', name: 'Sentence', note: "B's voice carried on: the agents named in a sentence, then where it runs and the command" },
  { id: '3', name: 'Sheet', note: 'A spec sheet in three columns: each system, each agent, and how to install it' },
  { id: '4', name: 'Roster', note: 'The agents first, each with the plan it signs in with; where it runs and the command in a line under' },
] as const
export type FootId = (typeof FEET)[number]['id']

/** The agents Althar runs (content/agents.ts), the ones most people know first. */
const FIRST: readonly Agent[] = [
  Agent.Claude,
  Agent.Codex,
  Agent.Copilot,
  Agent.Antigravity,
  Agent.Qwen,
  Agent.Kimi,
  Agent.Mistral,
  Agent.Grok,
  Agent.Junie,
  Agent.OpenCode,
]
const RUNS = [...AGENTS].sort((a, b) => FIRST.indexOf(a.id) - FIRST.indexOf(b.id))

/** Each system, and the build the releases have for it (lib/download.ts). */
const SYSTEMS: readonly { id: Os; name: string; build: string }[] = [
  { id: 'mac', name: 'macOS', build: 'Apple silicon and Intel' },
  { id: 'linux', name: 'Linux', build: 'AppImage' },
  { id: 'windows', name: 'Windows', build: 'Installer' },
]

/**
 * Names in a sentence, "a, b and c.", each its mark before it: a comma or the stop stays on the line with the name
 * before it, and "and" may start a line.
 */
function Listed({ items, end = '' }: { items: readonly { id: string; name: string; mark: ReactNode }[]; end?: string }) {
  const n = items.length
  return items.map((x, i) => (
    <Fragment key={x.id}>
      <span className={f.named}>
        {x.mark}
        {x.name}
        <span className={f.between}>{i < n - 2 ? ',' : i === n - 1 ? end : ''}</span>
      </span>
      {i === n - 2 ? <span className={f.between}> and </span> : i < n - 1 ? ' ' : null}
    </Fragment>
  ))
}

function Systems() {
  return SYSTEMS.map((x) => (
    <span key={x.id} className={f.system}>
      <OsMark id={x.id} size={14} />
      {x.name}
    </span>
  ))
}

/** The Homebrew command, and its copy button. */
function Command({ className }: { className?: string }) {
  return (
    <span className={cx(f.command, className)}>
      <code>
        <span aria-hidden="true">$ </span>
        {INSTALL.brew}
      </code>
      <span className="ch-root">
        <CopyButton value={INSTALL.brew} ghost />
      </span>
    </span>
  )
}

/** 1: the facts on one row over a hairline, the agents as their marks, their names on hover. */
function Row() {
  return (
    <div className={f.row}>
      <p className={f.fact}>
        <span className={f.label}>Runs on</span>
        <span className={f.value}>
          <Systems />
        </span>
      </p>
      <p className={f.fact}>
        <span className={f.label}>Agents</span>
        <span className={cx(f.value, f.marks)}>
          {RUNS.map((x) => (
            <span key={x.id} title={x.name}>
              <AgentMark agent={x.id} size={16} />
              <span className={f.hidden}>{x.name}</span>
            </span>
          ))}
        </span>
      </p>
      <div className={f.fact}>
        <span className={f.label}>Install</span>
        <Command />
      </div>
    </div>
  )
}

/** 2: B's sentence carried on, in a quieter size: every agent named, then where it runs and the command. */
function Sentence() {
  return (
    <div className={f.says}>
      <p className={f.works}>
        Works with <Listed items={RUNS.map((x) => ({ ...x, mark: <AgentMark agent={x.id} size={17} /> }))} end="." />
      </p>
      <div className={f.on}>
        <span className={f.onSystems}>
          On <Listed items={SYSTEMS.map((x) => ({ ...x, mark: <OsMark id={x.id} size={14} /> }))} />
        </span>
        <Command className={f.chip} />
      </div>
    </div>
  )
}

/** 3: a spec sheet, three columns between hairlines: each system and its build, each agent, how to install. */
function Sheet() {
  return (
    <div className={f.sheet}>
      <div className={f.column}>
        <p className={f.label}>Runs on</p>
        <ul className={f.list}>
          {SYSTEMS.map((x) => (
            <li key={x.id}>
              <a className={f.os} href={LINKS.releases}>
                <OsMark id={x.id} size={15} />
                <b>{x.name}</b>
                <span>{x.build}</span>
              </a>
            </li>
          ))}
        </ul>
      </div>
      <div className={f.column}>
        <p className={f.label}>
          Works with <span className={f.count}>{RUNS.length} agents</span>
        </p>
        <ul className={f.agentList}>
          {RUNS.map((x) => (
            <li key={x.id}>
              <AgentMark agent={x.id} size={16} />
              {x.name}
            </li>
          ))}
        </ul>
      </div>
      <div className={f.column}>
        <p className={f.label}>Install</p>
        <p className={f.how}>With Homebrew</p>
        <Command className={f.block} />
        <a className={f.more} href={LINKS.releases}>
          Or an installer for each system, on GitHub
          <span aria-hidden="true">→</span>
        </a>
      </div>
    </div>
  )
}

/** 4: the agents first, as a roster, each with what it signs in with; where it runs and the command in a line under. */
function Roster() {
  return (
    <div>
      <p className={f.rosterHead}>The agents you already use, on your own plans.</p>
      <ul className={f.roster}>
        {RUNS.map((x) => (
          <li key={x.id} className={f.cell}>
            <AgentMark agent={x.id} size={22} />
            <b>{x.name}</b>
            <span>{x.signIn}</span>
          </li>
        ))}
      </ul>
      <div className={f.fine}>
        <span className={f.systems}>
          <Systems />
        </span>
        <Command />
      </div>
    </div>
  )
}

/** The hero's foot, in the direction chosen on the lab's bar. */
export function Foot({ kind }: { kind: FootId }) {
  return (
    <div className={f.foot}>
      {kind === '1' && <Row />}
      {kind === '2' && <Sentence />}
      {kind === '3' && <Sheet />}
      {kind === '4' && <Roster />}
    </div>
  )
}
