import { Code } from '@althar/ui'
import { Fragment, type ReactNode } from 'react'

import projectHome from '../../home/bodies/desktop/screens/project-home-whole-1x.webp'
import { Footer } from '../../shared/footer/Footer'
import { Bar } from '../../shared/Bar'
import { Nav, NavSpace } from '../../shared/Nav'
import type { Block, Section, Table } from './content'
import { MOVES } from './content'
import { Lifecycle } from './Lifecycle'
import s from './bits.module.css'

/** Running text with **bold** for what's on screen and `code` for what's typed. */
export function Inline({ text }: { text: string }) {
  const parts = text.split(/(\*\*[^*]+\*\*|`[^`]+`)/g)
  return (
    <>
      {parts.map((part, i) =>
        part.startsWith('**') ? (
          <b key={i}>{part.slice(2, -2)}</b>
        ) : part.startsWith('`') ? (
          <Code key={i}>{part.slice(1, -1)}</Code>
        ) : (
          <Fragment key={i}>{part}</Fragment>
        ),
      )}
    </>
  )
}

/** Tables and figures numbered through a chapter, as a book numbers them: Table 4.2, Figure 4.1. */
export function numbering(sections: readonly Section[], chapterNo: number) {
  const labels = new Map<Block, string>()
  let tables = 0
  let figures = 0
  for (const section of sections)
    for (const block of section.blocks) {
      if ('table' in block) labels.set(block, `Table ${chapterNo}.${++tables}`)
      if ('figure' in block) labels.set(block, `Figure ${chapterNo}.${++figures}`)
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
              <tr key={row[0]}>
                {row.map((cell, i) =>
                  i === 0 ? (
                    <th key={i} scope="row">
                      {cell}
                    </th>
                  ) : (
                    <td key={i}>{cell}</td>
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

/** The figure of a task's stages, with its numbered moves under it. */
export function LifecycleFigure({ caption, label, moves = false }: { caption: string; label?: string; moves?: boolean }) {
  return (
    <figure className={s.figure}>
      <div className={s.plate}>
        <Lifecycle />
      </div>
      <figcaption>
        {label && <span className={s.label}>{label}</span>}
        {caption}
      </figcaption>
      {moves && (
        <ol className={s.moves}>
          {MOVES.map((m) => (
            <li key={m.no}>
              <span className={s.moveNo}>{m.no}</span>
              <span>{m.when}</span>
            </li>
          ))}
        </ol>
      )}
    </figure>
  )
}

/** A chapter's blocks, in the reading column every direction shares. */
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
        if ('table' in block) return <DataTable key={i} table={block.table} label={labels?.get(block)} />
        if ('figure' in block)
          return block.figure === 'lifecycle' ? (
            <LifecycleFigure key={i} caption={block.caption} label={labels?.get(block)} />
          ) : (
            <figure key={i} className={s.figure}>
              <img
                className={s.shot}
                src={projectHome}
                width={1680}
                height={1010}
                loading="lazy"
                alt="A project in Althar: the coordinator’s thread with a plan waiting to start, and the board beside it with Up next, Running and Needs you"
              />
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

/** The site around a direction: its bar and its footer. */
export function Shell({ children }: { children: ReactNode }) {
  return (
    <div className={s.shell}>
      <Bar />
      <div className={s.narrow}>
        <Nav />
        <NavSpace />
      </div>
      {children}
      <Footer />
    </div>
  )
}
