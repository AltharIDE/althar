import { RuntimeState } from '@althar/ui/foundations'
import { CopyButton } from '@althar/ui/primitives'
import { type RuntimeEntry, Runtimes } from '@althar/ui/setup'
import { Fragment, type ReactNode, useEffect, useRef, useState } from 'react'

import { Agent, AGENTS } from '../../content/agents'
import { INSTALL, LINKS } from '../../content/facts'
import { useStill } from '../../lib/browser'
import { cx } from '../../lib/cx'
import { AgentMark, BRAND_OF } from '../../shared/AgentMark'
import { type Os, OsMark } from '../../shared/OsMark'
import { useSeen } from '../bodies/kit/seen'
import f from './Foot.module.css'

/*
 * PROTOTYPE (heroLab), rounds three and four: B is the hero, and these are
 * ways for its foot, under the roles, to say where Althar runs, which agents
 * it runs and how to install it. The lab's bar swaps them (1 to 8).
 */

export const FEET = [
  { id: '1', name: 'Row', note: 'One hairline row: where it runs, the agents as marks, the install command' },
  { id: '2', name: 'Sentence', note: "B's voice carried on: the agents named in a sentence, then where it runs and the command" },
  { id: '3', name: 'Sheet', note: 'A spec sheet in three columns: each system, each agent, and how to install it' },
  { id: '4', name: 'Roster', note: 'The agents first, each with the plan it signs in with; where it runs and the command in a line under' },
  { id: '5', name: 'Steps', note: 'For someone new: install it, bring your agents, open a project' },
  { id: '6', name: 'In the app', note: "The app's own Agents settings, from the kit: every agent, signed in on its own plan" },
  { id: '7', name: 'Index', note: "The agents' names set large, an index that ends on the next one" },
  { id: '8', name: 'Terminal', note: 'The install typed out on a quiet terminal as it comes into view; then the agents' },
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
        <span className={f.value}>
          <Marks />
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

/** The agents' marks in a row, their names for a screen reader and on hover. */
function Marks({ size = 16 }: { size?: number }) {
  return (
    <span className={f.marks}>
      {RUNS.map((x) => (
        <span key={x.id} title={x.name}>
          <AgentMark agent={x.id} size={size} />
          <span className={f.hidden}>{x.name}</span>
        </span>
      ))}
    </span>
  )
}

/** 5: for someone new, three steps in a row, each over a hairline: install it, bring your agents, open a project. */
function Steps() {
  return (
    <ol className={f.steps}>
      <li className={f.step}>
        <span className={f.num}>01</span>
        <b>Install it</b>
        <Command className={f.block} />
        <span className={f.stepNote}>
          Or an installer for <a href={LINKS.releases}>macOS, Linux or Windows</a>.
        </span>
      </li>
      <li className={f.step}>
        <span className={f.num}>02</span>
        <b>Bring your agents</b>
        <Marks size={18} />
        <span className={f.stepNote}>Claude Code, Codex and eight more, each signed in on the plan you already have.</span>
      </li>
      <li className={f.step}>
        <span className={f.num}>03</span>
        <b>Open a project</b>
        <span className={f.stepNote}>
          Point it at a folder or a repository, and ask for what you want. The coordinator plans it with you.
        </span>
      </li>
    </ol>
  )
}

/** What each agent is signed in on, as the app's Agents settings say it (setup/Runtimes): a plan, never a password. */
const PLAN: Record<Agent, string> = {
  [Agent.Claude]: 'Claude Max',
  [Agent.Codex]: 'ChatGPT Pro',
  [Agent.Copilot]: 'Copilot Pro',
  [Agent.Antigravity]: 'Google account',
  [Agent.Qwen]: 'Coding Plan',
  [Agent.Kimi]: 'Kimi Code membership',
  [Agent.Mistral]: 'Le Chat Pro',
  [Agent.Grok]: 'SuperGrok',
  [Agent.Junie]: 'JetBrains AI Pro',
  [Agent.OpenCode]: 'Your API key',
  [Agent.Gemini]: 'Google account',
  [Agent.Cursor]: 'Cursor Pro',
}
const SIGNED_IN: readonly RuntimeEntry[] = RUNS.map((x) => ({
  id: x.id,
  name: x.name,
  ...(BRAND_OF[x.id] ? { brand: BRAND_OF[x.id] } : {}),
  state: RuntimeState.Ready,
  account: PLAN[x.id],
}))

/** 6: the app's own Agents settings, drawn by the kit, every agent signed in; the words and the facts beside it. */
function InApp() {
  return (
    <div className={f.inApp}>
      <div className={f.inAppWords}>
        <p className={f.inAppHead}>Every agent you use, signed in as you.</p>
        <p className={f.inAppLine}>
          Althar asks each agent who it is signed in as, and never sees a password or a token. The work runs on the plans you already pay
          for.
        </p>
        <div className={f.inAppFacts}>
          <span className={f.systems}>
            <Systems />
          </span>
          <Command className={f.chip} />
        </div>
      </div>
      <div className={cx('ch-root', f.panel)}>
        <p className={f.panelHead}>Agents</p>
        <Runtimes label="Agents on this Mac" runtimes={SIGNED_IN} />
      </div>
    </div>
  )
}

/** 7: the agents' names set large, an index, ending on the next one; where it runs and the command on a row under. */
function Index() {
  return (
    <div className={f.index}>
      <p className={f.label}>Works with</p>
      <p className={f.names}>
        {RUNS.map((x) => (
          <Fragment key={x.id}>
            <span className={f.indexName}>{x.name}</span>
            <span className={f.slash} aria-hidden="true">
              {' / '}
            </span>
          </Fragment>
        ))}
        <em>and the next one.</em>
      </p>
      <div className={f.row}>
        <p className={f.fact}>
          <span className={f.label}>Runs on</span>
          <span className={f.value}>
            <Systems />
          </span>
        </p>
        <div className={f.fact}>
          <span className={f.label}>Install</span>
          <Command />
        </div>
      </div>
    </div>
  )
}

/** What Homebrew says as it installs Althar, as it says it (the version is the latest). */
const BREW_SAYS = [
  '==> Tapping altharide/tap',
  '==> Downloading Althar-0.12.0-arm64.dmg',
  '==> Installing Cask althar',
  "==> Moving App 'Althar.app' to '/Applications/Althar.app'",
  'althar was successfully installed!',
]
const KEY_MS = 34
const LINE_MS = 420

/** 8: the install typed out on a quiet terminal once it comes into view (at once, with motion reduced); then the agents. */
function Terminal() {
  const plate = useRef<HTMLDivElement>(null)
  const seen = useSeen(plate, 0.6)
  const still = useStill()
  const total = INSTALL.brew.length + BREW_SAYS.length
  const [step, setStep] = useState(0)
  useEffect(() => {
    if (!seen || still) return
    let n = 0
    let id = 0
    const next = () => {
      n += 1
      setStep(n)
      if (n < total) id = window.setTimeout(next, n < INSTALL.brew.length ? KEY_MS : LINE_MS)
    }
    id = window.setTimeout(next, 500)
    return () => clearTimeout(id)
  }, [seen, still, total])
  const at = still ? total : step
  const typed = Math.min(at, INSTALL.brew.length)
  const said = Math.max(0, at - INSTALL.brew.length)
  return (
    <div className={f.terminal}>
      <div ref={plate} className={f.plate}>
        <div className={f.plateBar}>
          <span className={f.lights} aria-hidden="true">
            <i />
            <i />
            <i />
          </span>
          <span className={f.plateName}>Terminal</span>
          <span className="ch-root">
            <CopyButton value={INSTALL.brew} ghost />
          </span>
        </div>
        <pre className={f.shell} aria-label={`$ ${INSTALL.brew}`}>
          <span className={f.prompt}>$ </span>
          {INSTALL.brew.slice(0, typed)}
          {said === 0 && <span className={f.caret} />}
          {BREW_SAYS.slice(0, said).map((line) => (
            <span key={line} className={line.startsWith('==>') ? f.said : f.done}>
              {'\n'}
              {line}
            </span>
          ))}
          {said === BREW_SAYS.length && (
            <>
              {'\n'}
              <span className={f.prompt}>$ </span>
              <span className={f.caret} />
            </>
          )}
        </pre>
      </div>
      <div className={f.then}>
        <p className={f.label}>Then</p>
        <p className={f.thenHead}>Open it, and sign in to the agents you already use.</p>
        <Marks size={18} />
        <p className={f.thenNote}>
          On <OsMark id="linux" size={13} /> Linux or <OsMark id="windows" size={13} /> Windows?{' '}
          <a href={LINKS.releases}>
            Installers on GitHub <span aria-hidden="true">→</span>
          </a>
        </p>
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
      {kind === '5' && <Steps />}
      {kind === '6' && <InApp />}
      {kind === '7' && <Index />}
      {kind === '8' && <Terminal />}
    </div>
  )
}
