import { Lab, labBrand } from '@althar/ui/foundations'
import type { ModelInfo } from '@althar/ui/primitives'
import { type ReactNode, useState } from 'react'

import { Agent } from '../../content/agents'
import { CODEX, GEMINI_PRO, OPUS, QWEN } from '../bodies/kit/world'
import { Dock, type Lead } from './Dock'
import { Screen } from './Screen'
import { Stage } from './Stage'

/*
 * PROTOTYPE (heroLab), round two, C, "Agents": the window shows one project at
 * work, and on its light a dock of the agents Althar runs. Choose one and the
 * task starts over with it leading: the coordinator says so and the plan
 * seats its model, another lab reviewing. Who it is for is said in the line.
 */

const model = (id: string, name: string, lab: Lab): ModelInfo => ({ id, name, short: name, mark: labBrand(lab), runtime: id, efforts: [] })

const LEADS: readonly Lead[] = [
  { agent: Agent.Claude, name: 'Claude Code', model: OPUS },
  { agent: Agent.Codex, name: 'Codex', model: CODEX },
  { agent: Agent.Antigravity, name: 'Google Antigravity', model: GEMINI_PRO },
  { agent: Agent.Qwen, name: 'Qwen Code', model: QWEN },
  { agent: Agent.Kimi, name: 'Kimi Code', model: model('kimi-k2', 'Kimi K2', Lab.Moonshot) },
  { agent: Agent.Mistral, name: 'Mistral Vibe', model: model('devstral-2', 'Devstral 2', Lab.Mistral) },
  { agent: Agent.Grok, name: 'Grok Build', model: model('grok-4', 'Grok 4', Lab.XAI) },
]

export function HeroC({ nav }: { nav?: ReactNode }) {
  const [on, setOn] = useState<Agent>(Agent.Claude)
  const lead = LEADS.find((x) => x.agent === on)!.model
  return (
    <Stage
      nav={nav}
      line="A free, open-source desktop IDE for Claude Code, Codex and every other agent. For designers, engineers and design engineers."
      view={<Screen view="project" lead={lead} />}
      onLight={<Dock items={LEADS} on={on} onPick={setOn} />}
    />
  )
}
