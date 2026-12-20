import { Icon } from '@althar/ui/foundations'
import { Button, Delta, HoverCard } from '@althar/ui/primitives'
import { useState } from 'react'

import { hunkOf } from '../change.ts'
import type { DirectionProps } from '../LabReview.tsx'
import { Hunk, inlineCode } from '../parts/Hunk.tsx'
import { SOURCES } from '../record.ts'
import { startAt } from '../state.ts'
import { CALLS, type Call, CHAPTERS, ROUTINE } from '../story.ts'
import s from './Calls.module.css'

/*
 * D · The calls to make. The review as the few decisions only the person
 * can make, the riskiest first: what the change chose, what it costs, what
 * the record says of it (or that it never came up), and the lines it rests
 * on. Each is answered (fine as it is, or a question for the lead) and
 * folds to a line. The rest of the change is routine, a line per chapter,
 * opened when wanted. Questions go to the lead as one message. J and K go
 * from call to call.
 */

type Answer = { readonly kind: 'fine' } | { readonly kind: 'ask'; readonly text: string }

export function Calls({ keys }: DirectionProps) {
  const [answers, setAnswers] = useState<ReadonlyMap<string, Answer>>(new Map())
  const [on, setOn] = useState<string | null>(startAt(CALLS[0]!.id))
  const [sent, setSent] = useState(false)
  const answer = (id: string, one: Answer | null) => {
    setAnswers((now) => {
      const next = new Map(now)
      if (one === null) next.delete(id)
      else next.set(id, one)
      return next
    })
    if (one !== null) setOn(CALLS.find((call) => call.id !== id && !answers.has(call.id))?.id ?? null)
    else setOn(id)
  }
  keys.current = (event) => {
    const at = CALLS.findIndex((one) => one.id === on)
    const by = event.key === 'j' ? 1 : event.key === 'k' ? -1 : 0
    if (by === 0) return false
    const next = CALLS[at + by]
    if (next !== undefined) setOn(next.id)
    return true
  }
  const asks = [...answers.values()].filter((one) => one.kind === 'ask').length

  return (
    <div className={s.page}>
      <div className={s.column}>
        <header className={s.head}>
          <p className={s.lede}>
            {inlineCode(
              'One loop per host now reads every open pull request’s checks, in one call on GitHub where it was 28 a minute, and a failure wakes the lead once through a follow-up. Most of it follows the plan; these are the calls it made that are yours.',
            )}
          </p>
          <p className={s.count}>
            {answers.size} of {CALLS.length} answered
          </p>
        </header>
        <ol className={s.calls}>
          {CALLS.map((call, index) => (
            <CallCard
              key={call.id}
              call={call}
              n={index + 1}
              open={on === call.id}
              answer={answers.get(call.id)}
              onOpen={() => setOn(on === call.id ? null : call.id)}
              onAnswer={(one) => answer(call.id, one)}
            />
          ))}
        </ol>
        <section className={s.routine} aria-label="The rest">
          <h3 className={s.routineTitle}>The rest is routine</h3>
          <ul className={s.routineList}>
            {ROUTINE.map((one) => (
              <Routine key={one.chapter} chapter={one.chapter} says={one.says} />
            ))}
          </ul>
        </section>
        {asks > 0 && (
          <footer className={s.send}>
            {sent ? (
              <span className={s.sent}>
                <Icon name="check" size={14} /> Sent to the lead
              </span>
            ) : (
              <>
                <span className={s.sendWhat}>{asks === 1 ? '1 question' : `${asks} questions`} for the lead</span>
                <Button variant="signal" onClick={() => setSent(true)}>
                  Send to the lead
                </Button>
              </>
            )}
          </footer>
        )}
      </div>
    </div>
  )
}

function CallCard({
  call,
  n,
  open,
  answer,
  onOpen,
  onAnswer,
}: {
  call: Call
  n: number
  open: boolean
  answer: Answer | undefined
  onOpen: () => void
  onAnswer: (answer: Answer | null) => void
}) {
  const [asking, setAsking] = useState<string | null>(null)
  if (answer !== undefined)
    return (
      <li className={s.answered}>
        <span className={s.tick}>
          <Icon name={answer.kind === 'fine' ? 'check' : 'chat'} size={13} />
        </span>
        <span className={s.answeredClaim}>{inlineCode(call.claim)}</span>
        <span className={s.answeredHow}>{answer.kind === 'fine' ? 'Fine as it is' : 'Asking the lead'}</span>
        <button type="button" className={s.undo} onClick={() => onAnswer(null)}>
          Change
        </button>
      </li>
    )
  return (
    <li className={s.call} data-open={open || undefined}>
      <button type="button" className={s.callHead} onClick={onOpen} aria-expanded={open}>
        <span className={s.n}>{n}</span>
        <span className={s.claim}>{inlineCode(call.claim)}</span>
        <Icon name={open ? 'chevronU' : 'chevronD'} size={14} className={s.chevron} />
      </button>
      {open && (
        <div className={s.body}>
          <p className={s.matters}>{inlineCode(call.matters)}</p>
          {call.sources.length > 0 ? (
            <p className={s.sources}>
              <span className={s.sourcesName}>From</span>
              {call.sources.map((id) => {
                const source = SOURCES[id]
                return source === undefined ? null : (
                  <HoverCard key={id} width={320} card={<span className={s.quote}>{inlineCode(source.quote)}</span>}>
                    <button type="button" className={s.source}>
                      {source.label}
                    </button>
                  </HoverCard>
                )
              })}
            </p>
          ) : (
            <p className={s.unsaid}>
              <Icon name="info" size={13} /> Never came up in the task: no message, plan step or finding speaks to it.
            </p>
          )}
          <div className={s.code}>
            {call.code.map((excerpt, index) => {
              const before = call.code[index - 1]
              const same = before !== undefined && before.hunk.split('#')[0] === excerpt.hunk.split('#')[0]
              return <Hunk key={index} excerpt={excerpt} showPath={!same} caption={false} />
            })}
          </div>
          {asking === null ? (
            <div className={s.answers}>
              <Button icon="check" onClick={() => onAnswer({ kind: 'fine' })}>
                Fine as it is
              </Button>
              <Button variant="quiet" icon="chat" onClick={() => setAsking(call.ask)}>
                Ask the lead
              </Button>
            </div>
          ) : (
            <div className={s.asking} data-own-escape>
              <textarea
                className={s.field}
                value={asking}
                rows={2}
                onChange={(event) => setAsking(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Escape') {
                    event.stopPropagation()
                    setAsking(null)
                  }
                }}
                // biome-ignore lint: the box opens to be written in
                autoFocus
              />
              <div className={s.answers}>
                <Button variant="quiet" onClick={() => setAsking(null)}>
                  Cancel
                </Button>
                <Button onClick={() => onAnswer({ kind: 'ask', text: asking })}>Add question</Button>
              </div>
            </div>
          )}
        </div>
      )}
    </li>
  )
}

function Routine({ chapter: id, says }: { chapter: string; says: string }) {
  const [open, setOpen] = useState(false)
  const chapter = CHAPTERS.find((one) => one.id === id)
  if (chapter === undefined) return null
  const hunks = chapter.hunks.map(hunkOf)
  const add = hunks.reduce((sum, hunk) => sum + hunk.add, 0)
  const del = hunks.reduce((sum, hunk) => sum + hunk.del, 0)
  const files = new Set(hunks.map((hunk) => hunk.path)).size
  return (
    <li className={s.routineItem} data-open={open || undefined}>
      <button type="button" className={s.routineHead} onClick={() => setOpen(!open)} aria-expanded={open}>
        <Icon name={open ? 'chevronD' : 'chevron'} size={13} className={s.chevron} />
        <span className={s.routineSays}>{inlineCode(says)}</span>
        <span className={s.routineMeta}>
          {files === 1 ? '1 file' : `${files} files`}
          <Delta {...(add > 0 ? { add } : {})} {...(del > 0 ? { del } : {})} />
        </span>
      </button>
      {open && (
        <div className={s.routineHunks}>
          {chapter.hunks.map((hunk, index) => {
            const before = chapter.hunks[index - 1]
            const same = before !== undefined && before.split('#')[0] === hunk.split('#')[0]
            return <Hunk key={hunk} excerpt={{ hunk }} showPath={!same} />
          })}
        </div>
      )}
    </li>
  )
}
