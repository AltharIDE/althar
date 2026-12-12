import { Brand, BrandMark, Icon } from '@althar/ui/foundations'
import { type ReactNode, useRef, useState } from 'react'

import { AGENTS } from '../../content/agents'
import { cx } from '../../lib/cx'
import { AgentMark } from '../../shared/AgentMark'
import { KM } from '../altitude/Altitude'
import { useScrolled } from '../bodies/kit/scroll'
import { AnyMark } from '../hero/Foot'
import p from '../Home.module.css'
import s from './Connections.module.css'

/*
 * What Althar works with: the agents it runs and any that speaks ACP across
 * the top, then the code hosts and trackers it has connectors for
 * (packages/connectors), and any MCP server or skill, each group on a flat
 * tint, each name lighting as the list comes up the window.
 */

interface Item {
  id: string
  name: string
  mark: ReactNode
}

const brand = (b: Brand) => <BrandMark brand={b} size={20} />

const GROUPS: ReadonlyArray<{ name: string; items: readonly Item[]; wide?: boolean }> = [
  {
    name: 'Agents',
    wide: true,
    items: [
      ...AGENTS.map((a) => ({ id: a.id, name: a.name, mark: <AgentMark agent={a.id} size={20} /> })),
      { id: 'acp', name: 'Any agent that speaks ACP', mark: <AnyMark size={20} /> },
    ],
  },
  {
    name: 'Code',
    items: [
      { id: 'github', name: 'GitHub', mark: brand(Brand.GitHub) },
      { id: 'gitlab', name: 'GitLab', mark: brand(Brand.GitLab) },
      { id: 'bitbucket', name: 'Bitbucket', mark: brand(Brand.Bitbucket) },
    ],
  },
  {
    name: 'Issues',
    items: [
      { id: 'linear', name: 'Linear', mark: brand(Brand.Linear) },
      { id: 'jira', name: 'Jira', mark: brand(Brand.Jira) },
      { id: 'trello', name: 'Trello', mark: brand(Brand.Trello) },
      { id: 'clickup', name: 'ClickUp', mark: brand(Brand.ClickUp) },
      { id: 'github-issues', name: 'GitHub Issues', mark: brand(Brand.GitHub) },
    ],
  },
  {
    name: 'Everything else',
    items: [
      { id: 'mcp', name: 'Any MCP server', mark: <Icon name="plug" size={20} /> },
      { id: 'skill', name: 'Any skill', mark: <Icon name="knowledge" size={20} /> },
    ],
  },
]

/** How many names there are, and where each group's start in the count. */
const NAMES = GROUPS.reduce((n, g) => n + g.items.length, 0)
const STARTS = GROUPS.map((_, i) => GROUPS.slice(0, i).reduce((n, g) => n + g.items.length, 0))

export function Connections() {
  const box = useRef<HTMLElement>(null)
  const [lit, setLit] = useState(Infinity)
  // Each name lights as the list comes up the window.
  useScrolled(box, { enter: true }, (at) => setLit(Math.round(Math.min(1, Math.max(0, (at - 0.15) / 0.75)) * NAMES)), 1)
  return (
    <section ref={box} id="connections" className={cx(p.scene, s.connections)} aria-labelledby="connections-h" data-km={KM.connections}>
      <div className={p.wrap}>
        <div className={cx(p.head, s.head)}>
          <h2 id="connections-h" className={cx(p.title, p.quiet)}>
            Works with <b>what you already use.</b>
          </h2>
          <p className={p.lead}>Connect each once, and every agent can use it.</p>
        </div>
        <ol className={s.groups}>
          {GROUPS.map((group, i) => (
            <li key={group.name} className={cx(s.cell, group.wide && s.wide)}>
              <h3 className={s.plate}>
                <b>{String(i + 1).padStart(2, '0')}</b> {group.name}
              </h3>
              <ul className={s.marks}>
                {group.items.map((item, k) => (
                  <li key={item.id} data-on={STARTS[i]! + k < lit || undefined}>
                    {item.mark}
                    {item.name}
                  </li>
                ))}
              </ul>
            </li>
          ))}
        </ol>
      </div>
    </section>
  )
}
