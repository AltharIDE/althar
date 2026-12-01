import { Code, CopyButton } from '@althar/ui'
import { Fragment } from 'react'

import { AGENTS } from '../../content/agents'
import projectHome from '../../home/bodies/desktop/screens/project-home-whole-1x.webp'
import { AgentMark } from '../../shared/AgentMark'
import type { Block, Table } from './content'
import { Lifecycle } from './Lifecycle'
import s from './bits.module.css'

/** Running text: **bold** for what's on screen, `code` for what's typed, and [a link](#slug) to another page or [section](#slug--id). */
export function Inline({ text }: { text: string }) {
  const parts = text.split(/(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\(#[\w-]+\))/g)
  return (
    <>
      {parts.map((part, i) => {
        if (part.startsWith('**')) return <b key={i}>{part.slice(2, -2)}</b>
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

/** Tables and figures numbered through a page: Table 2, Figure 1. */
export function numbering(blocks: readonly Block[]) {
  const labels = new Map<Block, string>()
  let tables = 0
  let figures = 0
  for (const block of blocks) {
    if ('table' in block) labels.set(block, `Table ${++tables}`)
    if ('figure' in block) labels.set(block, `Figure ${++figures}`)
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
                      {cell}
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
              <code>{block.code}</code>
              <CopyButton value={block.code} ghost />
            </div>
          )
        if ('agents' in block) return <AgentList key={i} />
        if ('table' in block) return <DataTable key={i} table={block.table} label={labels?.get(block)} />
        if ('figure' in block)
          return (
            <figure key={i} className={s.figure}>
              {block.figure === 'lifecycle' ? (
                <div className={s.plate}>
                  <Lifecycle />
                </div>
              ) : (
                <img
                  className={s.shot}
                  src={projectHome}
                  width={1680}
                  height={1010}
                  loading="lazy"
                  alt="A project in Althar: the coordinator’s thread with a plan waiting to start, and the board beside it with Up next, Running and Needs you"
                />
              )}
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
