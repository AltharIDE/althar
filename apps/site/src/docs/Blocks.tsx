import { Icon } from '@althar/ui/foundations'
import { Code, CopyButton } from '@althar/ui/primitives'
import { Fragment } from 'react'

import type { Block } from '../content/docs'
import { LINKS } from '../content/facts'
import { OS_NAME, OsMark } from '../shared/OsMark'
import { Out } from '../shared/Out'
import s from './Blocks.module.css'

/*
 * A docs page's blocks, and its running text: what's on screen in bold, a
 * settings path set as the path it is (⚙ Settings › About Althar), what's
 * typed in code, a link to elsewhere with the site's arrow out.
 */

const RUNS = /(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\([^)\s]+\))/g
const LINK = /^\[([^\]]+)\]\(([^)\s]+)\)$/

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

export function Inline({ text }: { text: string }) {
  return (
    <>
      {text.split(RUNS).map((run, i) => {
        if (run.startsWith('**')) return <OnScreen key={i} text={run.slice(2, -2)} />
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
