import type { MouseEvent } from 'react'

import { cx } from '../../lib/cx'
import { DataTable, LifecycleFigure, Shell } from './bits'
import { ACTIONS, chapter, LEVELS, LIFECYCLES, MOVES, NODES, PARTS_OF_A_TASK, RULES, STAGES, type Node } from './content'
import type { DirectionProps } from './Directions'
import s from './Model.module.css'

/*
 * C · Model. The docs as Althar's model, learned from the ground up: the
 * things Althar is made of and how they relate, drawn as one map that is
 * also the way round. Each concept's page is written like a specification:
 * where it sits in the model, its lifecycle and the moves between its
 * states, the rules that always hold, and what the model calls each thing,
 * for anyone building on Althar or reading its code.
 */

/* The map's edges, as paths between the nodes in content.ts. */
const EDGES: readonly { d: string; label?: [string, number, number]; dashed?: boolean; to: string[] }[] = [
  { d: 'M480 56 V80 H185 V104', to: ['Project', 'Repositories'] },
  { d: 'M480 56 V80 H350 V104', to: ['Project', 'Rules'] },
  { d: 'M480 56 V80 H580 V104', to: ['Project', 'Coordinator'] },
  { d: 'M580 144 V192', label: ['plans', 590, 172], to: ['Coordinator', 'Task'] },
  { d: 'M505 212 H415', label: ['asks', 446, 205], to: ['Task', 'Needs you'] },
  { d: 'M830 144 V212 H655', label: ['runs as lead and steps', 670, 205], dashed: true, to: ['Agents and accounts', 'Task'] },
  { d: 'M580 232 V256 H310 V280', to: ['Task', 'Lead'] },
  { d: 'M580 256 H460 V280', to: ['Task', 'Steps'] },
  { d: 'M580 256 H620 V280', to: ['Task', 'Workspace'] },
  { d: 'M580 256 H795 V280', label: ['ends in', 740, 250], to: ['Task', 'Pull request'] },
]

const NEAR = new Set(['Task', 'Coordinator', 'Needs you', 'Agents and accounts', 'Lead', 'Steps', 'Workspace', 'Pull request', 'Project'])

function ModelMap({ focus, go, compact = false }: { focus?: string; go: DirectionProps['go']; compact?: boolean }) {
  const open = (e: MouseEvent) => {
    e.preventDefault()
    go('page')
  }
  const lit = (name: string) => !focus || NEAR.has(name)
  return (
    <div className={cx(s.map, compact && s.compact)}>
      <svg
        viewBox="0 0 960 330"
        role="group"
        aria-label="Althar’s model: a project has repositories, rules and a coordinator; the coordinator plans tasks; a task has a lead, steps, a workspace and ends in a pull request; it asks you in Needs you; agents and accounts run as its lead and steps."
      >
        {EDGES.map((e) => (
          <g key={e.d} className={cx(s.edge, focus && !e.to.every(lit) && s.faint, e.dashed && s.dashed)}>
            <path d={e.d} />
            {e.label && (
              <text x={e.label[1]} y={e.label[2]}>
                {e.label[0]}
              </text>
            )}
          </g>
        ))}
        {NODES.map((n: Node) => (
          <a
            key={n.name}
            href="#c-page"
            onClick={open}
            className={cx(s.node, n.name === focus && s.focus, focus && !lit(n.name) && s.faint)}
          >
            <rect x={n.x} y={n.y} width={n.w} height={40} rx={9} />
            <text x={n.x + n.w / 2} y={n.y + 25} textAnchor="middle">
              {n.name}
            </text>
          </a>
        ))}
      </svg>
    </div>
  )
}

export function Model({ view, go }: DirectionProps) {
  return <Shell>{view === 'front' ? <Front go={go} /> : <Spec go={go} />}</Shell>
}

function Front({ go }: Pick<DirectionProps, 'go'>) {
  return (
    <main id="main" className={s.front}>
      <header className={s.head}>
        <h1 className={s.title}>How Althar works</h1>
        <p className={s.lede}>
          Althar is a few things and how they relate. Each page takes one of them: where it sits, its lifecycle, the rules that always hold,
          and what the code calls it.
        </p>
      </header>
      <ModelMap go={go} />
      <section className={s.levels}>
        <h2 className={s.over}>Learn it in this order</h2>
        <ol>
          {LEVELS.map((level, i) => (
            <li key={level.name} className={s.level}>
              <p className={s.levelName}>
                <span>{i + 1}</span>
                {level.name}
              </p>
              <ul>
                {level.slugs.map((slug) => {
                  const c = chapter(slug)
                  return (
                    <li key={slug}>
                      <a
                        href="#c-page"
                        onClick={(e) => {
                          e.preventDefault()
                          go('page')
                        }}
                      >
                        <b>{c.name}</b>
                        <span>{c.note}</span>
                      </a>
                    </li>
                  )
                })}
              </ul>
            </li>
          ))}
        </ol>
      </section>
      <section className={s.also}>
        <div>
          <h2 className={s.over}>Reference</h2>
          <p>Task states and actions · Settings · Project rules · Words</p>
        </div>
        <div>
          <h2 className={s.over}>When something goes wrong</h2>
          <p>Stuck tasks · Updates and your data · Reporting a problem</p>
        </div>
      </section>
    </main>
  )
}

function Spec({ go }: Pick<DirectionProps, 'go'>) {
  return (
    <main id="main" className={s.spec}>
      <header className={s.specHead}>
        <div className={s.specTitle}>
          <p className={s.over}>In the model · Level 2, How work is planned and done</p>
          <h1>Task</h1>
          <p className={s.lede}>
            One piece of work with an outcome, usually one change: a conversation with its lead, and the parts it has taken on.
          </p>
          <dl className={s.relations}>
            <div>
              <dt>Belongs to</dt>
              <dd>Project</dd>
            </div>
            <div>
              <dt>Made by</dt>
              <dd>Coordinator, the board, the composer, or a lead</dd>
            </div>
            <div>
              <dt>Has</dt>
              <dd>Lead, Steps, Workspace</dd>
            </div>
            <div>
              <dt>Asks</dt>
              <dd>Needs you</dd>
            </div>
            <div>
              <dt>Ends in</dt>
              <dd>Pull request, or Done</dd>
            </div>
            <div>
              <dt>Read first</dt>
              <dd>
                <a href="#c-page">Coordinator</a>
              </dd>
            </div>
          </dl>
        </div>
        <ModelMap focus="Task" go={go} compact />
      </header>

      <article className={s.body}>
        <section className={s.part}>
          <h2>Lifecycle</h2>
          <p className={s.p}>A task is always in one stage. It moves only by the eight moves below; nothing else changes its stage.</p>
          <LifecycleFigure caption="A task’s stages and the moves between them." />
          <DataTable
            table={{
              caption: 'The moves, numbered as in the figure',
              head: ['Move', 'From', 'To', 'When'],
              rows: MOVES.map((m) => [String(m.no), m.from, m.to, m.when]),
            }}
          />
        </section>

        <section className={s.part}>
          <h2>Rules that always hold</h2>
          <ol className={s.rules}>
            {RULES.map((rule, i) => (
              <li key={rule}>
                <span>R{i + 1}</span>
                {rule}
              </li>
            ))}
          </ol>
        </section>

        <section className={s.part}>
          <h2>Parts</h2>
          <DataTable table={PARTS_OF_A_TASK} />
        </section>

        <section className={s.part}>
          <h2>Actions</h2>
          <DataTable table={ACTIONS} />
        </section>

        <section className={s.part}>
          <h2>In the model</h2>
          <p className={s.p}>
            For anyone reading Althar’s code or building on it. Underneath, a task and its run each keep a lifecycle of their own, in{' '}
            <code>@althar/domain</code>.
          </p>
          <div className={s.lifecycles}>
            {LIFECYCLES.map((l) => (
              <div key={l.name} className={s.lifecycle}>
                <p className={s.lifecycleName}>{l.name}</p>
                <p className={s.states}>
                  {l.states.map((st) => (
                    <code key={st}>{st}</code>
                  ))}
                </p>
                <p className={s.lifecycleNote}>{l.note}</p>
              </div>
            ))}
          </div>
          <DataTable
            table={{
              caption: 'Each stage on screen, and what the model holds',
              head: ['On screen', 'In the model'],
              rows: STAGES.map((st) => [st.name, st.model]),
            }}
          />
        </section>
      </article>
    </main>
  )
}
