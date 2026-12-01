import { Code, CopyButton, Icon } from '@althar/ui'
import { Fragment } from 'react'

import { cx } from '../../lib/cx'

import { AGENTS } from '../../content/agents'
import { AgentMark } from '../../shared/AgentMark'
import { OS_NAME, OsMark, type Os } from '../../shared/OsMark'
import { LINKS } from '../../content/facts'
import type { Block, Shot, Table } from './content'
import { DrawingOf } from './Drawings'
import { Lifecycle } from './Lifecycle'
import s from './bits.module.css'

/* What a bold word is on screen decides how it's set: a stage wears the board's dot, in the board's colours (cobalt for work at hand, violet for what waits on you); a control looks like the quiet button it is; a settings path reads as one. */
const STATES: Record<string, 'live' | 'you' | 'ring' | 'draft' | 'done' | 'stopped' | 'warm'> = {
  Running: 'live',
  'Up next': 'ring',
  'Waiting to start': 'ring',
  'Being planned': 'draft',
  'Needs you': 'you',
  Stuck: 'you',
  'Waiting on you': 'you',
  'Ready to accept': 'you',
  Finished: 'you',
  'Nothing built': 'you',
  Settled: 'done',
  Stopped: 'stopped',
  'Held back': 'warm',
  'Out of usage': 'warm',
}
const CONTROLS = new Set([
  'Start now',
  'Hold',
  'Sign in',
  'Start anyway',
  'Send now',
  'Try again',
  'Review again',
  'Post review',
  'Post again',
  'Edit',
  'Discard',
  'File issue',
  'Accept',
  'Done',
  'Keep for later',
  'Skip the review',
  'Change the team',
  'Leave out',
  'Remove from Althar',
  'Clean up',
  'Run',
  'Run again',
  'Try it once now',
  'New automation',
  'Copy to this Mac…',
  'Report this',
  'See what’s sent',
  'Allow all',
  'Resume',
  'Abandon',
  'Reopen',
  'Stop the task',
  'Follow-up',
  'Comment',
  'Approve',
  'Request changes',
  'Save to repo',
])

export function Term({ text }: { text: string }) {
  const state = STATES[text]
  if (state)
    return (
      <span className={s.state}>
        <span className={cx(s.dot, s[state])} aria-hidden="true" />
        {text}
      </span>
    )
  if (CONTROLS.has(text)) return <span className={s.control}>{text}</span>
  if (text.includes(' › '))
    return (
      <span className={s.path}>
        <Icon name="gear" size={13} />
        {text.split(' › ').map((part, i) => (
          <Fragment key={part}>
            {i > 0 && <span className={s.sep}>›</span>}
            {part}
          </Fragment>
        ))}
      </span>
    )
  return <b>{text}</b>
}

/** Running text: **bold** for what's on screen, `code` for what's typed, and [a link](#slug) to another page or [section](#slug--id). */
export function Inline({ text }: { text: string }) {
  const parts = text.split(/(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\(#[\w-]+\))/g)
  return (
    <>
      {parts.map((part, i) => {
        if (part.startsWith('**')) return <Term key={i} text={part.slice(2, -2)} />
        if (part.startsWith('`')) return <Code key={i}>{part.slice(1, -1)}</Code>
        const link = /^\[([^\]]+)\]\((#[\w-]+)\)$/.exec(part)
        if (link)
          return (
            <a key={i} href={link[2]} className={s.link}>
              {link[1]}
            </a>
          )
        return <Fragment key={i}>{part}</Fragment>
      })}
    </>
  )
}

const SHOTS = import.meta.glob<string>('./pictures/*.webp', { eager: true, import: 'default' })
export const shotSrc = (name: Shot) => SHOTS[`./pictures/${name}.webp`]!

/** A framed screen from the brand pack: the window on the night, the aurora under it. */
export function Framed({ name, alt, className }: { name: Shot; alt: string; className?: string }) {
  return <img className={cx(s.framed, className)} src={shotSrc(name)} alt={alt} loading="lazy" />
}

/** Tables and figures numbered through a page: Table 2, Figure 1. */
export function numbering(blocks: readonly Block[]) {
  const labels = new Map<Block, string>()
  let tables = 0
  let figures = 0
  for (const block of blocks) {
    if ('table' in block) labels.set(block, `Table ${++tables}`)
    if ('figure' in block || 'shot' in block || 'drawing' in block) labels.set(block, `Figure ${++figures}`)
  }
  return labels
}

export function DataTable({ table, label }: { table: Table; label?: string }) {
  return (
    <figure className={s.table}>
      <figcaption>
        {label && <span className={s.label}>{label}</span>}
        {table.caption}
      </figcaption>
      <div className={s.scroll}>
        <table>
          <thead>
            <tr>
              {table.head.map((h) => (
                <th key={h} scope="col">
                  {h}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {table.rows.map((row) => (
              <tr key={row.join('|')}>
                {row.map((cell, i) =>
                  i === 0 ? (
                    <th key={i} scope="row">
                      <Term text={cell} />
                    </th>
                  ) : (
                    <td key={i}>
                      <Inline text={cell} />
                    </td>
                  ),
                )}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </figure>
  )
}

/** The agents Althar runs, and the plan each signs in with: the site's own list (content/agents.ts). */
function AgentList() {
  return (
    <ul className={s.agents}>
      {AGENTS.map((agent) => (
        <li key={agent.id}>
          <AgentMark agent={agent.id} size={18} />
          <b>{agent.name}</b>
          <span>{agent.signIn}</span>
        </li>
      ))}
    </ul>
  )
}

const SYSTEMS: readonly { id: Os; files: string }[] = [
  { id: 'mac', files: '.dmg, or Homebrew' },
  { id: 'windows', files: 'The installer' },
  { id: 'linux', files: 'AppImage, .deb or .rpm' },
]

/** The latest release, for each system: the releases page, where each file is. */
function Downloads() {
  return (
    <ul className={s.systems}>
      {SYSTEMS.map((sys) => (
        <li key={sys.id}>
          <a href={`${LINKS.releases}/latest`} target="_blank" rel="noreferrer">
            <span className={s.osMark}>
              <OsMark id={sys.id} size={20} />
            </span>
            <b>{OS_NAME[sys.id]}</b>
            <span>{sys.files}</span>
          </a>
        </li>
      ))}
    </ul>
  )
}

/** A page's blocks, in the reading column. */
export function Blocks({ blocks, labels }: { blocks: readonly Block[]; labels?: Map<Block, string> }) {
  return (
    <>
      {blocks.map((block, i) => {
        if ('p' in block)
          return (
            <p key={i} className={s.p}>
              <Inline text={block.p} />
            </p>
          )
        if ('list' in block)
          return (
            <ul key={i} className={s.list}>
              {block.list.map((item) => (
                <li key={item}>
                  <Inline text={item} />
                </li>
              ))}
            </ul>
          )
        if ('steps' in block)
          return (
            <ol key={i} className={s.steps}>
              {block.steps.map((step) => (
                <li key={step}>
                  <Inline text={step} />
                </li>
              ))}
            </ol>
          )
        if ('code' in block)
          return (
            <div key={i} className={s.code}>
              <span className={s.prompt} aria-hidden="true">
                $
              </span>
              <code>{block.code}</code>
              <CopyButton value={block.code} ghost tone="onDark" />
            </div>
          )
        if ('note' in block)
          return (
            <aside key={i} className={cx(s.note, block.tone === 'you' && s.noteYou)}>
              <Icon name={block.tone === 'you' ? 'hand' : 'info'} size={16} />
              <p>
                <Inline text={block.note} />
              </p>
            </aside>
          )
        if ('shot' in block)
          return (
            <figure key={i} className={s.figure}>
              <Framed name={block.shot} alt={block.alt} />
              <figcaption>
                {labels?.get(block) && <span className={s.label}>{labels.get(block)}</span>}
                {block.caption}
              </figcaption>
            </figure>
          )
        if ('agents' in block) return <AgentList key={i} />
        if ('download' in block) return <Downloads key={i} />
        if ('drawing' in block)
          return (
            <figure key={i} className={s.figure}>
              <DrawingOf name={block.drawing} />
              <figcaption>
                {labels?.get(block) && <span className={s.label}>{labels.get(block)}</span>}
                {block.caption}
              </figcaption>
            </figure>
          )
        if ('table' in block) return <DataTable key={i} table={block.table} label={labels?.get(block)} />
        if ('figure' in block)
          return (
            <figure key={i} className={s.figure}>
              <div className={s.plate}>
                <Lifecycle />
              </div>
              <figcaption>
                {labels?.get(block) && <span className={s.label}>{labels.get(block)}</span>}
                {block.caption}
              </figcaption>
            </figure>
          )
        return null
      })}
    </>
  )
}
