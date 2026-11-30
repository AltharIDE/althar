import type { MouseEvent } from 'react'

import { cx } from '../../lib/cx'
import { Blocks, DataTable, LifecycleFigure, Shell } from './bits'
import { ACTIONS, SETTLING, STAGES, TASKS } from './content'
import type { DirectionProps } from './Directions'
import s from './Concepts.module.css'

/*
 * B · Concepts, guides, reference. The docs as pages of four kinds, each
 * kind with one job: a concept explains how something works, a guide walks
 * through one job, reference lists every state, setting and word, and
 * troubleshooting starts from what went wrong. Every concept page has the
 * same anatomy, so a reader learns where to look once: what it is at a
 * glance, how it works, its lifecycle, then its reference, guides and words.
 */

const KINDS = [
  {
    kind: 'Concepts',
    job: 'How Althar works, in the order to learn it.',
    items: [
      'Projects',
      'Agents and accounts',
      'The coordinator',
      'How a task runs',
      'Steps and review',
      'Workspaces and branches',
      'Needs you',
      'Scheduling',
      'Workers',
      'Automations',
    ],
    numbered: true,
  },
  {
    kind: 'Guides',
    job: 'One job, start to finish.',
    items: [
      'Change a plan before it starts',
      'Run a task in your own checkout',
      'Point a task at a release branch',
      'Review someone’s pull request',
      'Add a second account for an agent',
      'Get a stuck task going again',
      'Turn on an automation',
      'Add a worker',
    ],
  },
  {
    kind: 'Reference',
    job: 'Every state, setting and word, to look up.',
    items: ['Task states and actions', 'Settings', 'Project rules', 'Keyboard shortcuts', 'Words'],
  },
  {
    kind: 'Troubleshooting',
    job: 'Starting from what went wrong.',
    items: ['A task is Stuck', 'An account is out of usage', 'An update couldn’t move your data', 'Reporting a problem'],
  },
] as const

const AT_A_GLANCE: readonly [string, string][] = [
  ['Is', 'One piece of work with an outcome, usually one change.'],
  ['Started by', 'The coordinator, the board, the composer, or another task’s lead.'],
  ['Done by', 'Its lead, with an agent on each step.'],
  ['Works in', 'Your own checkout (Local), or a worktree of its own.'],
  ['Ends', 'Accepted, Done, or abandoned. Never Failed.'],
]

const SETTINGS = {
  caption: 'Settings that change how tasks run',
  head: ['Setting', 'Where', 'What it changes'],
  rows: [
    ['New tasks start in', 'Project settings › General', 'Whether new tasks work Local or in a worktree.'],
    ['Work toward', 'Beside Run, or Project settings › General', 'The branch new tasks start from and open pull requests into.'],
    ['Agents at once', 'Settings', 'How many tasks’ agents work at the same time.'],
    [
      'Post reviews of my team’s pull requests without asking',
      'Settings',
      'Off by default. On, a review of a teammate’s pull request posts as soon as it’s drafted.',
    ],
  ],
}

const WORDS = {
  caption: 'Words this page uses',
  head: ['On screen', 'What it means'],
  rows: [
    ['Lead', 'The agent that owns a task: it implements, runs the steps and answers them.'],
    ['Step', 'One stage of a task: Implement, Review, Verify. Steps report back to the lead.'],
    ['Hold', 'Stops a plan’s countdown; it starts when you say.'],
    ['Stuck', 'A task that can’t finish without you.'],
    ['Settled', 'Calls answered, changes accepted, tasks abandoned, Finished tasks marked Done.'],
  ],
}

const ANATOMY = ['At a glance', 'How it works', 'Lifecycle', 'Reference', 'Guides', 'Words']

export function Concepts({ view, go }: DirectionProps) {
  return <Shell>{view === 'front' ? <Front go={go} /> : <ConceptPage go={go} />}</Shell>
}

const open = (go: DirectionProps['go']) => (e: MouseEvent) => {
  e.preventDefault()
  go('page')
}

function Front({ go }: Pick<DirectionProps, 'go'>) {
  return (
    <main id="main" className={s.front}>
      <header className={s.head}>
        <h1 className={s.title}>Althar documentation</h1>
        <p className={s.lede}>
          Concepts explain how Althar works. Guides take you through one job. Reference lists every state, setting and word. Troubleshooting
          starts from what went wrong.
        </p>
      </header>
      <div className={s.kinds}>
        {KINDS.map((k) => (
          <section key={k.kind} className={s.kind}>
            <h2>{k.kind}</h2>
            <p className={s.job}>{k.job}</p>
            <ol className={cx(s.items, 'numbered' in k && s.numbered)}>
              {k.items.map((item) => (
                <li key={item}>
                  <a href="#b-page" onClick={open(go)} className={cx(item === TASKS.title && s.featured)}>
                    {item}
                  </a>
                </li>
              ))}
            </ol>
          </section>
        ))}
      </div>
    </main>
  )
}

function ConceptPage({ go }: Pick<DirectionProps, 'go'>) {
  const [what, plan, waiting, running, wrong] = TASKS.sections
  return (
    <main id="main" className={s.page}>
      <div className={s.top}>
        <nav className={s.kindsBar} aria-label="Kinds of page">
          {KINDS.map((k) => (
            <a
              key={k.kind}
              href="#b"
              aria-current={k.kind === 'Concepts' ? 'true' : undefined}
              onClick={(e) => {
                e.preventDefault()
                go('front')
              }}
            >
              {k.kind}
            </a>
          ))}
        </nav>
        <nav className={s.anatomy} aria-label="On this page">
          {ANATOMY.map((a) => (
            <a key={a} href="#b-page">
              {a}
            </a>
          ))}
        </nav>
      </div>

      <article className={s.article}>
        <header className={s.pageHead}>
          <p className={s.crumb}>
            <span className={s.kindTag}>Concept 4 of 10</span>
          </p>
          <h1>{TASKS.title}</h1>
          <p className={s.lede}>{TASKS.lede}</p>
        </header>

        <section className={s.glance} aria-label="At a glance">
          <dl>
            {AT_A_GLANCE.map(([k, v]) => (
              <div key={k}>
                <dt>{k}</dt>
                <dd>{v}</dd>
              </div>
            ))}
          </dl>
        </section>

        <section className={s.block}>
          <h2>How it works</h2>
          {[what!, plan!, waiting!, running!, wrong!].map((sec) => (
            <div key={sec.id} className={s.sub}>
              <h3>{sec.title}</h3>
              <Blocks blocks={sec.blocks.filter((b) => !('figure' in b))} />
            </div>
          ))}
        </section>

        <section className={s.block}>
          <h2>Lifecycle</h2>
          <LifecycleFigure caption="Where a task stands, from its plan to Settled." />
          <DataTable
            table={{
              caption: 'Each stage, and where you see it',
              head: ['Stage', 'Where it shows'],
              rows: STAGES.map((st) => [
                st.name,
                st.name === 'Being planned' || st.name === 'Waiting to start'
                  ? 'The coordinator’s thread, as the plan’s card'
                  : st.name === 'Settled'
                    ? 'Settled, beside the board'
                    : 'The board',
              ]),
            }}
          />
        </section>

        <section className={s.block}>
          <h2>Reference</h2>
          <DataTable table={SETTLING} />
          <DataTable table={ACTIONS} />
          <DataTable table={SETTINGS} />
        </section>

        <section className={s.block}>
          <h2>Guides</h2>
          <ul className={s.guides}>
            {KINDS[1].items
              .slice(0, 3)
              .concat(KINDS[1].items[5])
              .map((g) => (
                <li key={g}>
                  <a href="#b-page">{g}</a>
                </li>
              ))}
          </ul>
        </section>

        <section className={s.block}>
          <h2>Words</h2>
          <DataTable table={WORDS} />
        </section>

        <nav className={s.turn} aria-label="Previous and next concepts">
          <a href="#b-page">
            <span>← Concept 3</span>
            <b>The coordinator</b>
          </a>
          <a href="#b-page" className={s.next}>
            <span>Concept 5 →</span>
            <b>Steps and review</b>
          </a>
        </nav>
      </article>
    </main>
  )
}
