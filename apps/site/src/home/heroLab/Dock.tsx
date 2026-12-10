import type { ModelInfo } from '@althar/ui/primitives'

import type { Agent } from '../../content/agents'
import { AgentMark } from '../../shared/AgentMark'
import p from './Pickers.module.css'

/*
 * PROTOTYPE (heroLab), a picker: a row of the agents Althar runs, on the
 * window's light, as a dock is under a desktop. Choose one and the project
 * in the window starts over with it leading the work: the coordinator says
 * so, and the plan's seat has its model.
 */

export interface Lead {
  agent: Agent
  name: string
  model: ModelInfo
}

export function Dock({ items, on, onPick }: { items: readonly Lead[]; on: Agent; onPick: (agent: Agent) => void }) {
  const chosen = items.find((x) => x.agent === on)
  return (
    <div className={p.dock}>
      <span className={p.dockSays} aria-live="polite">
        <span className={p.dockLabel}>Who builds it</span>
        <b>{chosen?.name}</b>
        <span>{chosen?.model.name}</span>
      </span>
      <div className={p.marks} role="group" aria-label="Who builds it">
        {items.map((x) => (
          <button
            key={x.agent}
            type="button"
            className={p.mark}
            aria-pressed={x.agent === on}
            aria-label={`${x.name}, ${x.model.name}`}
            title={x.name}
            onClick={() => onPick(x.agent)}
          >
            <AgentMark agent={x.agent} size={20} />
          </button>
        ))}
      </div>
    </div>
  )
}
