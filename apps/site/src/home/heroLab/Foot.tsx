import { useId } from 'react'

import { Agent, AGENTS } from '../../content/agents'
import { LINKS } from '../../content/facts'
import { AgentMark } from '../../shared/AgentMark'
import { type Os, OsMark } from '../../shared/OsMark'
import f from './Foot.module.css'
import type { FootId } from './LabBar'

/*
 * PROTOTYPE (heroLab): the hero's foot, without the Homebrew command now, in
 * the directions the lab's bar swaps: 1, two columns between hairlines, where
 * it runs and the agents it works with; 2, three facts in large type; 3, the
 * agents in one row with a line under them; 4, none. Each says what's new
 * since: any agent that speaks the Agent Client Protocol joins, not only the
 * ten built in.
 */

/** The agents built in (content/agents.ts), the ones most people know first. */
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

/** A few that join over ACP, from its registry, as the README names them. */
const JOIN = 'Cursor, Gemini CLI, Goose'

/** Each system, and the build the releases have for it (lib/download.ts). */
const SYSTEMS: readonly { id: Os; name: string; build: string }[] = [
  { id: 'mac', name: 'macOS', build: 'Apple silicon and Intel' },
  { id: 'linux', name: 'Linux', build: 'AppImage' },
  { id: 'windows', name: 'Windows', build: 'Installer' },
]

/** The install docs, for every system, and the docs on the agents: what pays for each, how it signs in, and how another joins. */
const DOCS = { install: '/docs', agents: '/docs/agents' } as const

/** Any agent that speaks ACP: a dashed ring with a plus where its mark would be. */
function AnyMark({ size }: { size: number }) {
  return (
    <svg className={f.any} viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
      <circle cx="12" cy="12" r="10.5" fill="none" stroke="currentColor" strokeWidth="1.2" strokeDasharray="2.4 2.2" />
      <path d="M12 7.5v9M7.5 12h9" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
    </svg>
  )
}

function More({ href, children }: { href: string; children: string }) {
  return (
    <a className={f.more} href={href}>
      {children}
      <span aria-hidden="true">→</span>
    </a>
  )
}

/** 1: two columns between hairlines: where it runs, and the agents with any ACP one at their end. */
function Columns() {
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
        <More href={LINKS.releases}>Every build, on GitHub</More>
      </div>
      <div className={f.column}>
        <p className={f.label} id={`${id}-with`}>
          Works with <span className={f.count}>any agent that speaks ACP</span>
        </p>
        <ul className={f.agents} aria-labelledby={`${id}-with`}>
          {RUNS.map((x) => (
            <li key={x.id}>
              <AgentMark agent={x.id} size={16} />
              {x.name}
            </li>
          ))}
          <li className={f.anyone}>
            <AnyMark size={16} />
            <span>
              {JOIN} <span className={f.soft}>and the rest</span>
            </span>
          </li>
        </ul>
        <More href={DOCS.agents}>How each signs in, and how another joins</More>
      </div>
    </div>
  )
}

/** 2: three facts in large type, each a line and a way on under it. */
function Facts() {
  return (
    <ul className={f.facts}>
      <li className={f.fact}>
        <p className={f.said}>
          Free, <span className={f.soft}>and open source.</span>
        </p>
        <p className={f.why}>Apache License 2.0. Every line of it is on GitHub.</p>
        <More href={LINKS.repo}>Read the code</More>
      </li>
      <li className={f.fact}>
        <p className={f.said}>
          macOS, Linux <span className={f.soft}>and Windows.</span>
        </p>
        <p className={f.why}>Apple silicon and Intel, an AppImage, and an installer.</p>
        <p className={f.marks} aria-hidden="true">
          {SYSTEMS.map((x) => (
            <OsMark key={x.id} id={x.id} size={18} />
          ))}
        </p>
        <More href={DOCS.install}>Install it</More>
      </li>
      <li className={f.fact}>
        <p className={f.said}>
          Any agent <span className={f.soft}>that speaks ACP.</span>
        </p>
        <p className={f.why}>Claude Code, Codex and eight more built in; {JOIN} and the rest join from Settings.</p>
        <p className={f.marks} aria-hidden="true">
          {RUNS.map((x) => (
            <AgentMark key={x.id} agent={x.id} size={18} />
          ))}
          <AgentMark agent={Agent.Cursor} size={18} />
          <AgentMark agent={Agent.Gemini} size={18} />
          <AnyMark size={18} />
        </p>
        <More href={DOCS.agents}>How each signs in</More>
      </li>
    </ul>
  )
}

/** 3: the agents in one row, the ACP ring at its end, and the rest in a line under them. */
function LineUp() {
  const id = useId()
  return (
    <div className={f.lineup}>
      <p className={f.label} id={`${id}-with`}>
        Works with
      </p>
      <ul className={f.row} aria-labelledby={`${id}-with`}>
        {RUNS.map((x) => (
          <li key={x.id}>
            <AgentMark agent={x.id} size={26} />
            <span>{x.name}</span>
          </li>
        ))}
        <li className={f.anyone}>
          <AnyMark size={26} />
          <span>Any ACP agent</span>
        </li>
      </ul>
      <p className={f.under}>
        Runs on{' '}
        <a href={DOCS.install}>
          <OsMark id="mac" size={14} />
          macOS
        </a>
        ,{' '}
        <a href={DOCS.install}>
          <OsMark id="linux" size={14} />
          Linux
        </a>{' '}
        and{' '}
        <a href={DOCS.install}>
          <OsMark id="windows" size={14} />
          Windows
        </a>
        . Free, and open source under the Apache License.
      </p>
    </div>
  )
}

export function Foot({ take }: { take: FootId }) {
  if (take === '1') return <Columns />
  if (take === '2') return <Facts />
  if (take === '3') return <LineUp />
  return null
}
