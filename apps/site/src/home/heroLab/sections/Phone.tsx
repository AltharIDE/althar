import { Icon, type IconName, ProjectInk, ProjectMark } from '@althar/ui/foundations'
import { type CSSProperties, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react'

import { Agent } from '../../../content/agents'
import { cx } from '../../../lib/cx'
import { AgentMark } from '../../../shared/AgentMark'
import p from './Phone.module.css'

/*
 * PROTOTYPE (heroLab): Althar's phone app, drawn from its own screens
 * (althar-mobile: ui/NeedsYou, Deck, AskCard, Light, app/project, ui/Thread),
 * its tokens, its words and its demo projects, since it has no screenshots yet
 * and doesn't run on the web. Laid out at an iPhone's 390 points and zoomed
 * to the room it's given. Deck: what needs you, its cards dealt one after
 * another, Althar's light standing behind; Board: a project's lanes; Thread:
 * a task's conversation with its lead. A picture: nothing in it can be pressed.
 */

export type PhoneScreen = 'deck' | 'board' | 'thread'

/** The device's width: the screen's 390 points and the bezel round it. */
const DEVICE = 414

const LABEL: Record<PhoneScreen, string> = {
  deck: 'Althar on a phone: three things need you, a question from Lantern on top of the deck',
  board: 'Althar on a phone: the Atlas project’s board, one thing needing you, two tasks running and one up next',
  thread: 'Althar on a phone: a task’s thread, its lead fixing map label contrast, and a box to write to it',
}

export function Phone({ screen, className, still = false }: { screen: PhoneScreen; className?: string; still?: boolean }) {
  const box = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = box.current
    if (!el) return
    const fit = () => el.style.setProperty('--z', String(el.clientWidth / DEVICE))
    fit()
    const watch = new ResizeObserver(fit)
    watch.observe(el)
    return () => watch.disconnect()
  }, [])
  return (
    <div ref={box} className={cx(p.fit, className)} role="img" aria-label={LABEL[screen]}>
      <div className={p.device}>
        <div className={p.screen}>
          {screen === 'deck' ? <DeckScreen still={still} /> : screen === 'board' ? <BoardScreen /> : <ThreadScreen />}
          <StatusBar />
          <i className={p.island} />
          <i className={p.indicator} />
        </div>
      </div>
    </div>
  )
}

function StatusBar() {
  return (
    <div className={p.status}>
      <b>9:41</b>
      <span className={p.glyphs}>
        <svg viewBox="0 0 18 12" aria-hidden="true">
          {[0, 1, 2, 3].map((i) => (
            <rect key={i} x={i * 4.6} y={8 - i * 2.4} width="3.2" height={4 + i * 2.4} rx="0.8" />
          ))}
        </svg>
        <svg viewBox="0 0 16 12" aria-hidden="true">
          <path d="M8 11.2 5.6 8.7a3.4 3.4 0 0 1 4.8 0zM3.4 6.5a6.5 6.5 0 0 1 9.2 0l-1.1 1.1a5 5 0 0 0-7 0zM1.2 4.3a9.6 9.6 0 0 1 13.6 0l-1.1 1.1a8 8 0 0 0-11.4 0z" />
        </svg>
        <span className={p.battery}>
          <i />
        </span>
      </span>
    </div>
  )
}

/** Althar's light: columns standing at the screen's foot, tallest in the middle, breathing while work runs. */
function Light() {
  return (
    <div className={p.light} aria-hidden="true">
      {Array.from({ length: 23 }, (_, i) => {
        const d = (i - 11) / 11
        return <i key={i} style={{ '--h': `${Math.round((1 - d * d * 0.85) * 100)}%`, '--i': i } as CSSProperties} />
      })}
    </div>
  )
}

function TabBar() {
  const tabs: readonly [IconName, string][] = [
    ['house', 'Home'],
    ['folder', 'Projects'],
    ['gear', 'Settings'],
  ]
  return (
    <nav className={p.tabs}>
      {tabs.map(([icon, name], i) => (
        <span key={name} className={cx(p.tab, i === 0 && p.tabOn)}>
          <Icon name={icon} size={22} />
          {name}
        </span>
      ))}
    </nav>
  )
}

/* ---- Deck: what needs you ---- */

interface Ask {
  project: string
  seed: string
  ink: ProjectInk
  word: string
  title: string
  brief: string
  code?: string
  write?: string
}

const ASKS: readonly Ask[] = [
  {
    project: 'Lantern',
    seed: 'lantern',
    ink: ProjectInk.Plum,
    word: 'Question',
    title: 'Choose how captions follow the playhead',
    brief: 'When someone jumps ahead, should captions follow the playhead at once, or wait until they press Play?',
    write: 'Write instead',
  },
  {
    project: 'Atlas',
    seed: 'atlas',
    ink: ProjectInk.Teal,
    word: 'Permission',
    title: 'Refresh the map style preview',
    brief: 'Writing generated tiles needs permission.',
    code: 'bun run tiles:preview',
  },
  {
    project: 'Ledger',
    seed: 'ledger',
    ink: ProjectInk.Ochre,
    word: 'Ready to accept',
    title: 'Keep quotes and newlines intact in CSV exports',
    brief: 'Values with commas, quotes or line breaks are quoted now. Reviewed by GPT-6.2 Sol: clean.',
    write: 'Ask for changes',
  },
]

/** How long each card stays on top before the next is dealt up. */
const DEAL = 3600

function AskCard({ ask, big }: { ask: Ask; big?: boolean }) {
  return (
    <article className={cx(p.card, big && p.big)}>
      <div className={p.inner}>
        <p className={p.proj}>
          <ProjectMark seed={ask.seed} ink={ask.ink} size={16} />
          {ask.project}
        </p>
        <p className={p.word}>{ask.word}</p>
        <h4 className={big ? p.titleBig : p.title}>{ask.title}</h4>
        <p className={big ? p.briefBig : p.brief}>{ask.brief}</p>
        {ask.code && <code className={p.code}>{ask.code}</code>}
      </div>
      <div className={p.foot}>
        {ask.write && <span className={p.quiet}>{ask.write}</span>}
        <span className={p.open}>Open</span>
      </div>
    </article>
  )
}

function DeckScreen({ still }: { still: boolean }) {
  const box = useRef<HTMLDivElement>(null)
  const [top, setTop] = useState(0)
  // Dealt only while it's in view, and never with reduced motion.
  useEffect(() => {
    const el = box.current
    if (!el || still || matchMedia('(prefers-reduced-motion: reduce)').matches) return
    let timer = 0
    const io = new IntersectionObserver(([e]) => {
      window.clearInterval(timer)
      if (e?.isIntersecting) timer = window.setInterval(() => setTop((t) => (t + 1) % ASKS.length), DEAL)
    })
    io.observe(el)
    return () => {
      io.disconnect()
      window.clearInterval(timer)
    }
  }, [still])
  return (
    <div ref={box} className={p.page}>
      <Light />
      <header className={p.bar}>
        <span className={p.home}>
          <i className={p.print} />
          <b>Studio</b>
          <Icon name="chevronD" size={15} />
        </span>
        <span className={p.round}>
          <Icon name="pencil" size={17} />
        </span>
      </header>
      <div className={p.body}>
        <div className={p.deckHead}>
          <h3>
            <em>3</em> things need you
          </h3>
          <span className={p.all}>
            <Icon name="list" size={15} />
            All
          </span>
        </div>
        <div className={p.deck}>
          {ASKS.map((ask, i) => {
            const at = (i - top + ASKS.length) % ASKS.length
            return (
              <div key={ask.title} className={p.slot} data-at={at}>
                <AskCard ask={ask} big />
              </div>
            )
          })}
        </div>
        <section className={p.since}>
          <p className={p.sinceHead}>Since you looked</p>
          <Happened agent={Agent.Claude} who="Opus 5.5" did="merged" what="Improve map label contrast" />
          <Happened agent={Agent.Codex} who="GPT-6.2 Sol" did="started" what="Add a legend for walking routes" />
        </section>
      </div>
      <TabBar />
    </div>
  )
}

function Happened({ agent, who, did, what }: { agent: Agent; who: string; did: string; what: string }) {
  return (
    <p className={p.happened}>
      <AgentMark agent={agent} size={14} />
      <span>
        <b>{who}</b> {did} <em>{what}</em>
      </span>
    </p>
  )
}

/* ---- Board: a project's lanes ---- */

function Task({ agent, title, who, doing, live }: { agent: Agent; title: string; who: string; doing: string; live?: boolean }) {
  return (
    <div className={cx(p.card, p.task)}>
      <b>{title}</b>
      <span className={p.taskLine}>
        <AgentMark agent={agent} size={13} />
        {who} · <span className={live ? p.live : undefined}>{doing}</span>
      </span>
    </div>
  )
}

function Section({ count, children }: { count: number; children: ReactNode }) {
  return (
    <p className={p.section}>
      {children} <span>{count}</span>
    </p>
  )
}

function BoardScreen() {
  return (
    <div className={p.page}>
      <header className={p.bar}>
        <span className={p.back}>
          <Icon name="chevronL" size={17} />
          <ProjectMark seed="atlas" ink={ProjectInk.Teal} size={20} />
          <b>Atlas</b>
        </span>
        <span className={p.round}>
          <Icon name="plus" size={17} />
        </span>
      </header>
      <div className={p.body}>
        <div className={p.seg}>
          <span className={p.segOn}>Board</span>
          <span>Talk</span>
          <span>Artifacts</span>
        </div>
        <div>
          <Section count={1}>Needs you</Section>
          <AskCard ask={ASKS[1]!} />
        </div>
        <div className={p.lane}>
          <Section count={2}>Running</Section>
          <Task agent={Agent.Claude} title="Improve map label contrast" who="Opus 5.5" doing="Implementing" live />
          <Task agent={Agent.Codex} title="Add a legend for walking routes" who="GPT-6.2 Sol" doing="Reviewing" live />
        </div>
        <div className={p.lane}>
          <Section count={1}>Up next</Section>
          <Task agent={Agent.Claude} title="Check how map tiles read in print" who="Opus 5.5" doing="Starts in 4m" />
        </div>
      </div>
      <div className={p.composer}>
        <span>Tell the coordinator…</span>
        <i className={p.send}>
          <Icon name="up" size={16} />
        </i>
      </div>
    </div>
  )
}

/* ---- Thread: a task's conversation ---- */

function ThreadScreen() {
  return (
    <div className={p.page}>
      <header className={p.bar}>
        <span className={p.back}>
          <Icon name="chevronL" size={17} />
          <b className={p.threadTitle}>Improve map label contrast</b>
        </span>
      </header>
      <div className={cx(p.body, p.thread)}>
        <p className={p.you}>Labels get lost over the satellite layer. Can you fix the contrast?</p>
        <div className={p.said}>
          <p className={p.who}>
            <AgentMark agent={Agent.Claude} size={14} />
            Opus 5.5 <span>Lead</span>
          </p>
          <p>I’ll put a halo behind each label and pick its colour from the tile under it.</p>
        </div>
        <p className={p.worked}>
          Worked for 3m · 14 steps <Icon name="chevronD" size={13} />
        </p>
        <div className={p.said}>
          <p>Done. Every label has a 2px halo, and dark tiles get light text: 4.6:1 or better on all six styles.</p>
          <p className={p.file}>
            <code>src/map/labels.ts</code>
            <span className={p.add}>+38</span>
            <span className={p.del}>−6</span>
          </p>
        </div>
        <p className={p.state}>
          <AgentMark agent={Agent.Codex} size={13} />
          GPT-6.2 Sol is reviewing
        </p>
      </div>
      <div className={p.composer}>
        <span>Write to its lead</span>
        <i className={p.send}>
          <Icon name="up" size={16} />
        </i>
      </div>
    </div>
  )
}
