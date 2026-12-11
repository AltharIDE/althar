import { Agent, AGENTS } from '../../content/agents'
import { AgentMark } from '../../shared/AgentMark'
import f from './Foot.module.css'

/*
 * PROTOTYPE (heroLab): the hero's foot, as picked (round thirteen's Drift):
 * the agents it runs, each mark with its name, drifting slowly by and fading
 * at the edges, still under the pointer and for reduced motion; last, a
 * dashed ring with a plus, for any agent that speaks the Agent Client
 * Protocol. The systems it runs on are said elsewhere (sections/Systems).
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
const RUNS = [...AGENTS].sort((a, b) => FIRST.indexOf(a.id) - FIRST.indexOf(b.id))

/** Any agent that speaks ACP: a dashed ring with a plus where its mark would be. */
/** Any agent at all, ACP's: a dashed ring round a plus. */
export function AnyMark({ size }: { size: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
      <circle cx="12" cy="12" r="10.5" fill="none" stroke="currentColor" strokeWidth="1.2" strokeDasharray="2.4 2.2" />
      <path d="M12 7.5v9M7.5 12h9" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
    </svg>
  )
}

export function Foot() {
  const row = (copy: boolean) => (
    <ul className={f.row} aria-hidden={copy || undefined} aria-label={copy ? undefined : 'The agents it runs'}>
      {RUNS.map((x) => (
        <li key={x.id}>
          <AgentMark agent={x.id} size={20} />
          {x.name}
        </li>
      ))}
      <li className={f.any}>
        <AnyMark size={20} />
        Any agent that speaks ACP
      </li>
    </ul>
  )
  return (
    <div className={f.drift}>
      <div className={f.track}>
        {row(false)}
        {row(true)}
      </div>
    </div>
  )
}
