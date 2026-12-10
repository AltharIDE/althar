import { CopyButton } from '@althar/ui/primitives'
import { useId } from 'react'

import { Agent, AGENTS } from '../../content/agents'
import { INSTALL, LINKS } from '../../content/facts'
import { AgentMark } from '../../shared/AgentMark'
import { type Os, OsMark } from '../../shared/OsMark'
import f from './Foot.module.css'

/*
 * PROTOTYPE (heroLab): the hero's foot, as picked (round three's Sheet).
 * Three columns between hairlines: where Althar runs and the build for each,
 * the ten agents it runs, and how to install it. A column's label names its
 * list for a screen reader; each system leads to the install docs, the
 * agents to the docs on how each signs in.
 */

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
export const RUNS = [...AGENTS].sort((a, b) => FIRST.indexOf(a.id) - FIRST.indexOf(b.id))

/** Each system, and the build the releases have for it (lib/download.ts). */
const SYSTEMS: readonly { id: Os; name: string; build: string }[] = [
  { id: 'mac', name: 'macOS', build: 'Apple silicon and Intel' },
  { id: 'linux', name: 'Linux', build: 'AppImage' },
  { id: 'windows', name: 'Windows', build: 'Installer' },
]

/** The install docs, for every system, and the docs on the agents: what pays for each and how it signs in. */
const DOCS = { install: '/docs', agents: '/docs/agents' } as const

export function Foot() {
  const id = useId()
  return (
    <div className={f.sheet}>
      <div className={f.column}>
        <p className={f.label} id={`${id}-on`}>
          Runs on
        </p>
        <ul className={f.list} aria-labelledby={`${id}-on`}>
          {SYSTEMS.map((x) => (
            <li key={x.id}>
              <a className={f.os} href={DOCS.install}>
                <OsMark id={x.id} size={15} />
                <b>{x.name}</b>
                <span>{x.build}</span>
              </a>
            </li>
          ))}
        </ul>
      </div>
      <div className={f.column}>
        <p className={f.label} id={`${id}-with`}>
          Works with <span className={f.count}>{RUNS.length} agents</span>
        </p>
        <ul className={f.agents} aria-labelledby={`${id}-with`}>
          {RUNS.map((x) => (
            <li key={x.id}>
              <AgentMark agent={x.id} size={16} />
              {x.name}
            </li>
          ))}
        </ul>
        <a className={f.more} href={DOCS.agents}>
          What each needs, and how it signs in
          <span aria-hidden="true">→</span>
        </a>
      </div>
      <div className={f.column}>
        <p className={f.label} id={`${id}-get`}>
          Install
        </p>
        <p className={f.how}>With Homebrew</p>
        <span className={f.command}>
          <code>
            <span aria-hidden="true">$ </span>
            {INSTALL.brew}
          </code>
          <span className="ch-root">
            <CopyButton value={INSTALL.brew} ghost />
          </span>
        </span>
        <a className={f.more} href={LINKS.releases}>
          Or an installer for each system, on GitHub
          <span aria-hidden="true">→</span>
        </a>
      </div>
    </div>
  )
}
