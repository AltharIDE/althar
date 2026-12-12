import { Icon } from '@althar/ui/foundations'
import { Code, CopyButton } from '@althar/ui/primitives'
import { Fragment } from 'react'

import { AGENTS } from '../content/agents'
import { AGENT_DOCS, type AgentDoc, type Block, type Shot } from '../content/docs'
import { LINKS } from '../content/facts'
import { AgentMark } from '../shared/AgentMark'
import { OS_NAME, OsMark } from '../shared/OsMark'
import { Out } from '../shared/Out'
import firstRun from './pictures/first-run.webp'
import graph from './pictures/graph.webp'
import plan from './pictures/plan.webp'
import projectHome from './pictures/project-home.webp'
import review from './pictures/review.webp'
import s from './Blocks.module.css'
import { HowItFits } from './Drawing'
import { Setups, Trip } from './Scenes'

/*
 * A docs page's blocks, and its running text: what's on screen in bold, a
 * settings path set as the path it is (⚙ Settings › About Althar), a button
 * as the quiet button it is, what's typed in code, a link to elsewhere with
 * the site's arrow out.
 */

const RUNS = /(\*\*[^*]+\*\*|\[\[[^\]]+\]\]|`[^`]+`|\[[^\]]+\]\([^)\s]+\))/g
const LINK = /^\[([^\]]+)\]\(([^)\s]+)\)$/

/** The brand pack's framed screens, made for the docs as WebP (src/docs/pictures/). */
const SHOTS: Record<Shot, { src: string; width: number; height: number }> = {
  'first-run': { src: firstRun, width: 1440, height: 1116 },
  'project-home': { src: projectHome, width: 1440, height: 945 },
  plan: { src: plan, width: 1440, height: 1075 },
  graph: { src: graph, width: 1440, height: 727 },
  review: { src: review, width: 1440, height: 957 },
}

/** A word on screen: a settings path, as its parts with the gear before them; anything else, bold. */
function OnScreen({ text }: { text: string }) {
  if (!text.includes(' › ')) return <b>{text}</b>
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
}

/** A line of a command, its trailing comment, after `  #`, quieter than the command. */
function comment(line: string) {
  const at = line.indexOf('   #')
  if (at === -1) return line
  return (
    <>
      {line.slice(0, at)}
      <span className={s.comment}>{line.slice(at)}</span>
    </>
  )
}

export function Inline({ text }: { text: string }) {
  return (
    <>
      {text.split(RUNS).map((run, i) => {
        if (run.startsWith('**')) return <OnScreen key={i} text={run.slice(2, -2)} />
        if (run.startsWith('[['))
          return (
            <span key={i} className={s.button}>
              {run.slice(2, -2)}
            </span>
          )
        if (run.startsWith('`')) return <Code key={i}>{run.slice(1, -1)}</Code>
        const link = LINK.exec(run)
        if (link) {
          const out = /^https?:/.test(link[2]!)
          return (
            <a key={i} href={link[2]} className={s.link} {...(out ? { target: '_blank', rel: 'noreferrer' } : {})}>
              {link[1]}
              {out && <Out size={9} />}
            </a>
          )
        }
        return <Fragment key={i}>{run}</Fragment>
      })}
    </>
  )
}

const INSTALLS: Record<AgentDoc['install']['kind'], string> = {
  'with-althar': 'Comes with Althar',
  download: 'Althar downloads it',
  inside: 'Runs inside Althar',
  yours: 'Your own install',
}

/** An agent: its mark and name, what pays for it, then where it comes from and how it signs in. */
function AgentCard({ doc }: { doc: AgentDoc }) {
  const agent = AGENTS.find((a) => a.id === doc.agent)!
  const { install, signIn } = doc
  return (
    <li className={s.agent}>
      <div className={s.agentHead}>
        <span className={s.agentMark}>
          <AgentMark agent={agent.id} size={20} />
        </span>
        <span className={s.agentName}>
          <b>{doc.name ?? agent.name}</b>
          <span>{doc.plan}</span>
        </span>
      </div>
      <dl className={s.facts}>
        <div>
          <dt>Install</dt>
          <dd>
            {install.kind === 'download' && install.from ? `Althar downloads it from ${install.from}` : INSTALLS[install.kind]}
            {install.kind === 'yours' && (
              <a href={install.guide} target="_blank" rel="noreferrer" className={s.guide}>
                How
                <Out size={9} />
              </a>
            )}
          </dd>
        </div>
        <div>
          <dt>Sign in</dt>
          <dd>
            {signIn.kind === 'althar' ? (
              <>In Althar: {signIn.ways.charAt(0).toLowerCase() + signIn.ways.slice(1)}</>
            ) : (
              <>
                In Terminal: <Code>{signIn.line}</Code>
              </>
            )}
          </dd>
        </div>
      </dl>
    </li>
  )
}

export function Blocks({ blocks }: { blocks: readonly Block[] }) {
  return (
    <>
      {blocks.map((block, i) => {
        if ('p' in block)
          return (
            <p key={i} className={s.p}>
              <Inline text={block.p} />
            </p>
          )
        if ('terminal' in block)
          return (
            <div key={i} className={s.terminal}>
              <span className={s.prompt} aria-hidden="true">
                $
              </span>
              <code>{block.terminal}</code>
              <CopyButton value={block.terminal} ghost tone="onDark" />
            </div>
          )
        if ('code' in block)
          return (
            <div key={i} className={s.code}>
              <pre>
                <code>
                  {block.code.split('\n').map((line, n) => (
                    <span key={n} className={line.trimStart().startsWith('#') ? s.comment : undefined}>
                      {comment(line)}
                      {'\n'}
                    </span>
                  ))}
                </code>
              </pre>
              <span className={s.copy}>
                <CopyButton value={block.code} ghost tone="onDark" />
              </span>
            </div>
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
        if ('note' in block)
          return (
            <aside key={i} className={block.yours ? `${s.note} ${s.yours}` : s.note}>
              <Icon name={block.yours ? 'hand' : 'info'} size={16} />
              <p>
                <Inline text={block.note} />
              </p>
            </aside>
          )
        if ('shot' in block) {
          const shot = SHOTS[block.shot]
          return (
            <figure key={i} className={s.figure}>
              <img src={shot.src} width={shot.width} height={shot.height} alt={block.alt} loading="lazy" decoding="async" />
              <figcaption>{block.caption}</figcaption>
            </figure>
          )
        }
        if ('drawing' in block)
          return (
            <figure key={i} className={s.figure}>
              {block.drawing === 'how-it-fits' ? <HowItFits /> : block.drawing === 'setups' ? <Setups /> : <Trip />}
              <figcaption>{block.caption}</figcaption>
            </figure>
          )
        if ('table' in block)
          return (
            <div key={i} className={s.tableWrap}>
              <table className={s.table}>
                <thead>
                  <tr>
                    {block.table.head.map((cell, c) => (
                      <th key={c} scope="col">
                        {cell}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {block.table.rows.map((row) => (
                    <tr key={row[0]}>
                      {row.map((cell, c) =>
                        c === 0 ? (
                          <th key={c} scope="row">
                            <Inline text={cell} />
                          </th>
                        ) : (
                          <td key={c} data-head={block.table.head[c]}>
                            <Inline text={cell} />
                          </td>
                        ),
                      )}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )
        if ('terms' in block)
          return (
            <dl key={i} className={s.terms}>
              {block.terms.map((term) => (
                <div key={term.term}>
                  <dt>{term.term}</dt>
                  <dd>
                    <Inline text={term.says} />
                  </dd>
                </div>
              ))}
            </dl>
          )
        if ('agents' in block)
          return (
            <ul key={i} className={s.agents}>
              {AGENT_DOCS.map((doc) => (
                <AgentCard key={doc.name ?? doc.agent} doc={doc} />
              ))}
            </ul>
          )
        return (
          <ul key={i} className={s.systems}>
            {block.systems.map((system) => (
              <li key={system.os}>
                <a href={`${LINKS.releases}/latest`} target="_blank" rel="noreferrer">
                  <span className={s.mark}>
                    <OsMark id={system.os} size={20} />
                  </span>
                  <b>
                    {OS_NAME[system.os]}
                    <Out size={9} />
                  </b>
                  <span>{system.files}</span>
                </a>
              </li>
            ))}
          </ul>
        )
      })}
    </>
  )
}
