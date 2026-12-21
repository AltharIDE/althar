import { useNavigate } from '@tanstack/react-router'
import { useState } from 'react'

import { Icon } from '@althar/ui/foundations'
import { cx } from '../../../../packages/ui/src/lib/dom/cx'

import { useRun } from './acts.ts'
import {
  agoText,
  LandingLine,
  LeadOf,
  leadNow,
  lineOf,
  Mark,
  Peek,
  RunStrip,
  shareText,
  UsageFacts,
  WhileOut,
  Where,
  WORD,
} from './Peek.tsx'
import { type Child, type Standing } from './run.ts'
import { type Moment, OPEN_AT_LOAD } from './state.ts'
import s from './TasksFace.module.css'

/*
 * A: the run's tasks as a face of the lead's task, beside its conversation
 * and outputs (key R). At the top, how the run stands and what the plans have
 * left; then every task it started and its helpers, grouped by what the
 * person does with them: what needs them, what to land, what runs, what
 * waits, what landed. A row opens in place, with what it last said, a message
 * to it and its moves; what asks the person is open already.
 */

interface Group {
  readonly id: string
  readonly name: string
  readonly standings: ReadonlyArray<Standing>
  readonly folded?: boolean
}

const GROUPS: ReadonlyArray<Group> = [
  { id: 'you', name: 'Needs you', standings: ['asks', 'failed', 'conflict'] },
  { id: 'land', name: 'To land on rust-rewrite', standings: ['ready', 'landing'] },
  { id: 'held', name: 'Held for the week', standings: ['held'] },
  { id: 'working', name: 'Working', standings: ['working'] },
  { id: 'waiting', name: 'Waiting for what they build on', standings: ['waiting'] },
  { id: 'landed', name: 'Landed', standings: ['landed'], folded: true },
]

function Row({ one, open, onToggle }: { one: Child; open: boolean; onToggle: () => void }) {
  const navigate = useNavigate()
  return (
    <li className={cx(s.item, open && s.itemOpen)}>
      <button type="button" className={s.row} aria-expanded={open} onClick={onToggle}>
        <Mark standing={one.standing} />
        <span className={s.title}>
          <span className={s.titleText}>{one.title}</span>
          {one.helper && <span className={s.helper}>Helper</span>}
        </span>
        <span className={s.whereCell}>
          <Where one={one} />
        </span>
        <span className={s.leadCell}>
          <LeadOf lead={leadNow(one)} />
        </span>
        <span
          className={cx(s.line, (one.standing === 'asks' || one.standing === 'failed' || one.standing === 'conflict') && s.lineYou)}
          title={lineOf(one)}
        >
          {one.standing === 'held' || one.standing === 'waiting' || one.standing === 'working'
            ? lineOf(one)
            : `${WORD[one.standing]}: ${lineOf(one)}`}
        </span>
        <span className={s.share}>{shareText(one)}</span>
        <span className={s.ago}>{one.started === null ? '' : agoText(one.report.ago)}</span>
      </button>
      {open && (
        <div className={s.open}>
          <Peek
            one={one}
            {...(one.helper ? {} : { onOpen: () => void navigate({ to: '/threads/$threadId', params: { threadId: `th_${one.slug}` } }) })}
          />
        </div>
      )}
    </li>
  )
}

export function TasksFace({ moment }: { moment: Moment }) {
  const run = useRun(moment)
  const [opened, setOpened] = useState<ReadonlySet<string>>(
    () =>
      new Set([...run.filter((one) => one.standing === 'asks').map((one) => one.slug), ...(OPEN_AT_LOAD === null ? [] : [OPEN_AT_LOAD])]),
  )
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(new Set())
  const toggle = (slug: string) => {
    const next = new Set(opened)
    if (next.has(slug)) next.delete(slug)
    else next.add(slug)
    setOpened(next)
  }
  const tasks = run.filter((one) => !one.helper).length
  const helpers = run.filter((one) => one.helper).length
  return (
    <div className={s.face} data-direction="a">
      <div className={s.page}>
        <header className={s.head}>
          <div className={s.headRun}>
            <h2 className={s.count}>
              {tasks} tasks and {helpers} helpers
            </h2>
            <RunStrip run={run} />
          </div>
          <UsageFacts moment={moment} layout="stack" />
        </header>
        <WhileOut run={run} moment={moment} />
        {GROUPS.map((group) => {
          const these = run.filter((one) => group.standings.includes(one.standing))
          if (these.length === 0) return null
          const folded = group.folded === true && !unfolded.has(group.id)
          return (
            <section key={group.id} className={s.group} aria-label={group.name}>
              <h3 className={s.groupHead}>
                {group.folded === true ? (
                  <button
                    type="button"
                    className={s.fold}
                    aria-expanded={!folded}
                    onClick={() => setUnfolded(new Set([...unfolded, group.id].filter((id) => id !== group.id || folded)))}
                  >
                    <Icon name={folded ? 'chevron' : 'chevronD'} size={12} />
                    {group.name}
                  </button>
                ) : (
                  group.name
                )}
                <span className={s.groupCount}>{these.length}</span>
              </h3>
              {group.id === 'land' ? (
                <LandingLine run={run} moment={moment} className={s.landing} />
              ) : (
                !folded && (
                  <ul className={s.list}>
                    {these.map((one) => (
                      <Row key={one.slug} one={one} open={opened.has(one.slug)} onToggle={() => toggle(one.slug)} />
                    ))}
                  </ul>
                )
              )}
            </section>
          )
        })}
      </div>
    </div>
  )
}
