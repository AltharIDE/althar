import { AcceptCard } from '@althar/ui/board'
import { GraphNodeState, Icon, Logo, Verdict } from '@althar/ui/foundations'
import { Model } from '@althar/ui/primitives'
import { AltharLine, Markdown, Reviewer, type ReviewerFinding, Round, StepGraph, type StepGraphStep } from '@althar/ui/thread'
import { type ReactNode, type RefObject, useEffect, useRef, useState } from 'react'

import { cx } from '../../../lib/cx'
import { CODEX, OPUS, READY_TWO_REPOS } from '../../bodies/kit/world'
import { KM } from '../../story/Altitude'
import st from '../../story/Story.module.css'
import r from './Reviewed.module.css'

/*
 * PROTOTYPE (heroLab): copy and pasting, no more, without the scroll
 * playing it (round sixteen), four ways, the lab's bar picking one (1 to 4).
 * Each tells the same task, the one the README's graph shows: EU customers
 * see the wrong VAT rate on their invoices; the lead fixes it, a model from
 * another lab reviews it, the lead settles its two findings, the review
 * passes, and a draft pull request opens. 1, Graph: the app's step graph of
 * it, playing once on its own clock as it comes into view. 2, Relay: the
 * hand-offs as you make them today, each one through you, beside the same
 * hand-offs made between the agents, you at the end. 3, Arrives: what
 * reaches you, the board's ready card, and under it how it got there. 4,
 * Exchange: the review in the agents' own words, as the task's thread shows
 * it, nothing passing through you.
 */

export type ReviewTake = '1' | '2' | '3' | '4'

const ASKED = 'EU customers are seeing the wrong VAT rate on their invoice PDFs since Monday. Can you fix it?'
const TASK = { task: '441', title: 'Charge each EU customer their own VAT rate', pr: 1214 }

/** Whether `box` has come into view, once. */
function useSeen(box: RefObject<Element | null>, threshold = 0.35) {
  const [seen, setSeen] = useState(false)
  useEffect(() => {
    const el = box.current
    if (!el || seen) return
    const io = new IntersectionObserver(([e]) => e?.isIntersecting && setSeen(true), { threshold })
    io.observe(el)
    return () => io.disconnect()
  }, [box, seen, threshold])
  return seen
}

/** Counts from 0 to `to` a beat at a time once `on`, straight to `to` where motion is reduced; `again` starts it over. */
function useBeats(on: boolean, to: number, beat: number) {
  const [at, setAt] = useState(0)
  const [round, setRound] = useState(0)
  useEffect(() => {
    if (!on) return
    const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    let n = 0
    const every = window.setInterval(
      () => {
        n = still ? to : n + 1
        setAt(n)
        if (n >= to) window.clearInterval(every)
      },
      still ? 0 : beat,
    )
    return () => window.clearInterval(every)
  }, [on, to, beat, round])
  return {
    at,
    again: () => {
      setAt(0)
      setRound((n) => n + 1)
    },
  }
}

function Words({ title, lead, centred }: { title: ReactNode; lead: string; centred?: boolean }) {
  return (
    <div className={cx(r.words, centred && r.centred)}>
      <h2 id="review-h" className={st.title}>
        {title}
      </h2>
      <p className={r.lead}>{lead}</p>
    </div>
  )
}

const NO_MORE = (
  <>
    Copy and pasting. <b>No more.</b>
  </>
)

/* ---- 1: the step graph, playing once ---- */

const LANES = [
  { id: 'lead', who: { kind: 'model', model: OPUS }, lead: true },
  { id: 'reviewer', who: { kind: 'model', model: CODEX } },
  { id: 'althar', who: { kind: 'althar', name: 'Althar' } },
] as const

/** The task's steps as they end; each comes in at work, then done. */
const STEPS = [
  { id: 'implement', lane: 'lead', label: 'Implement', corner: '21m' },
  { id: 'review-1', lane: 'reviewer', label: 'Review 1', corner: '3m', outcome: '2 findings', warn: true },
  { id: 'settle-1', lane: 'lead', label: 'Settle', corner: '8m', outcome: '2 settled' },
  { id: 'review-2', lane: 'reviewer', label: 'Review 2', corner: '2m', outcome: 'Passed' },
  { id: 'publish', lane: 'althar', label: 'Pull request', corner: '9s', outcome: `Draft #${TASK.pr}` },
] as const

/** The steps `at` beats in: each beat starts one and the next ends it, so every other beat one is at work. */
function stepsAt(at: number): StepGraphStep[] {
  return STEPS.map((step, i) => {
    const state = at >= 2 * i + 2 ? GraphNodeState.Done : at >= 2 * i + 1 ? GraphNodeState.Now : GraphNodeState.Next
    const { outcome, warn, ...rest } = { outcome: undefined, warn: undefined, ...step }
    return {
      ...rest,
      round: 'r1',
      state,
      corner: state === GraphNodeState.Next ? 'next' : state === GraphNodeState.Now ? 'now' : step.corner,
      ...(state === GraphNodeState.Done && outcome ? { outcome } : {}),
      ...(state === GraphNodeState.Done && warn ? { warn } : {}),
    }
  })
}

const FACTS = [
  { title: 'Another lab reviews it', body: 'Claude’s work is read by GPT or Gemini, theirs by Claude, or any of it by an open model.' },
  { title: 'Fixed until it’s clean', body: 'The lead settles every finding, then the review goes round again, your criteria in hand.' },
  { title: 'Then it reaches you', body: 'A pull request with its checks passed, each finding kept at its line with what was done.' },
]

function Graph() {
  const box = useRef<HTMLDivElement>(null)
  const seen = useSeen(box)
  const { at, again } = useBeats(seen, STEPS.length * 2, 900)
  const done = at >= STEPS.length * 2
  return (
    <>
      <Words
        centred
        title={NO_MORE}
        lead="Every change is reviewed by a model from another lab and fixed until it’s clean, the two agents handing it back and forth themselves."
      />
      <div ref={box} className={r.graphFrame}>
        <div className={r.graph} inert aria-hidden="true">
          <StepGraph lanes={LANES} rounds={[{ id: 'r1', by: 'You asked', said: ASKED }]} steps={stepsAt(at)} />
        </div>
        <p className={r.graphSaid}>
          The task’s graph in Althar: implemented by Opus 5.5, reviewed by GPT-6.1 Sol, two findings settled, reviewed again, then a draft
          pull request.
        </p>
        <button type="button" className={r.again} onClick={again} disabled={!done} data-on={done || undefined}>
          <Icon name="reload" size={13} />
          Play again
        </button>
      </div>
      <ul className={r.facts}>
        {FACTS.map((f) => (
          <li key={f.title}>
            <b>{f.title}</b>
            <span>{f.body}</span>
          </li>
        ))}
      </ul>
    </>
  )
}

/* ---- 2: the relay, today and with Althar ---- */

const TODAY = [
  'The change, to another agent for review',
  'Its findings, back to the first',
  'The fix, across for another look',
  '“Clean”, back again. Then the next change',
]

const WITH = [
  { line: 'GPT-6.1 Sol reviews it: 2 findings', warn: true },
  { line: 'Opus 5.5 settles both' },
  { line: 'GPT-6.1 Sol reviews it again: passed' },
  { line: 'Checks pass, a draft pull request opens' },
]

function Keys() {
  return (
    <span className={r.keys} aria-label="Copy, paste">
      <kbd>⌘C</kbd>
      <kbd>⌘V</kbd>
    </span>
  )
}

function You({ small }: { small?: boolean }) {
  return <span className={cx(r.you, small && r.youSmall)}>You</span>
}

function Relay() {
  const box = useRef<HTMLDivElement>(null)
  const seen = useSeen(box)
  return (
    <>
      <Words
        centred
        title={NO_MORE}
        lead="Today every answer passes through you, one agent to the other and back. In Althar they hand it over themselves, and you see it once it’s clean."
      />
      <div ref={box} className={r.relay} data-seen={seen || undefined}>
        <figure className={cx(r.side, r.today)}>
          <figcaption className={r.sideName}>Today</figcaption>
          <div className={r.wires} aria-hidden="true">
            <span className={r.node}>
              <Model model={OPUS} />
            </span>
            <span className={cx(r.wire, r.through)}>
              <i className={r.packet} />
            </span>
            <You />
            <span className={cx(r.wire, r.through, r.late)}>
              <i className={r.packet} />
            </span>
            <span className={r.node}>
              <Model model={CODEX} />
            </span>
          </div>
          <ol className={r.hops}>
            {TODAY.map((line) => (
              <li key={line}>
                <Keys />
                {line}
              </li>
            ))}
          </ol>
          <p className={r.tally}>Four trips through you, every change.</p>
        </figure>
        <figure className={cx(r.side, r.with)}>
          <figcaption className={r.sideName}>
            <Logo size={14} />
            With Althar
          </figcaption>
          <div className={cx(r.wires, r.direct)} aria-hidden="true">
            <span className={r.node}>
              <Model model={OPUS} />
            </span>
            <span className={cx(r.wire, r.both)}>
              <i className={r.packet} />
            </span>
            <span className={r.node}>
              <Model model={CODEX} />
            </span>
            <span className={r.down} />
            <span className={r.landing}>
              <You small />
            </span>
          </div>
          <ol className={r.hops}>
            {WITH.map((hop) => (
              <li key={hop.line} data-warn={hop.warn || undefined}>
                <span className={r.tick} />
                {hop.line}
              </li>
            ))}
            <li className={r.yours}>
              <span className={r.tick} />
              Then it’s yours, ready to accept
            </li>
          </ol>
        </figure>
      </div>
    </>
  )
}

/* ---- 3: what reaches you, and how it got there ---- */

const PATH = [
  { what: 'Implemented', who: OPUS, took: '21m' },
  { what: 'Reviewed', who: CODEX, took: '3m', outcome: '2 findings', warn: true },
  { what: 'Settled', who: OPUS, took: '8m', outcome: 'Both fixed' },
  { what: 'Reviewed again', who: CODEX, took: '2m', outcome: 'Passed' },
  { what: 'Checks', took: '6m', outcome: '3 passed' },
  { what: 'Pull request', took: '9s', outcome: `Draft #${TASK.pr}` },
] as const

function Arrives() {
  const [open, setOpen] = useState(true)
  return (
    <div className={r.split}>
      <Words
        title={
          <>
            By the time it reaches you, <b>it’s been reviewed.</b>
          </>
        }
        lead="You see a change once a model from another lab has read it, its lead has fixed what was found and its checks pass. How it got there is under it, every step."
      />
      <div className={r.arrived}>
        <p className={r.laneName}>
          Ready to accept <span>1</span>
        </p>
        <AcceptCard
          task={TASK.task}
          title={TASK.title}
          prs={[{ repo: 'tally-api', number: TASK.pr, add: 86, del: 14 }]}
          {...(READY_TWO_REPOS.host ? { host: READY_TWO_REPOS.host } : {})}
          checks={3}
          at="just now"
        />
        <div className={r.receipt}>
          <button type="button" className={r.fold} aria-expanded={open} onClick={() => setOpen((was) => !was)}>
            How it got here
            <span>40m, without you</span>
            <Icon name="chevronD" size={15} />
          </button>
          {open && (
            <ol className={r.path}>
              {PATH.map((step) => (
                <li key={step.what} data-warn={('warn' in step && step.warn) || undefined}>
                  <span className={r.dot} />
                  <b>{step.what}</b>
                  <span className={r.by}>{'who' in step ? <Model model={step.who} /> : <span className={r.althar}>Althar</span>}</span>
                  <span className={r.outcome}>{'outcome' in step ? step.outcome : ''}</span>
                  <time>{step.took}</time>
                </li>
              ))}
            </ol>
          )}
        </div>
      </div>
    </div>
  )
}

/* ---- 4: the review in their own words ---- */

const FINDINGS: ReviewerFinding[] = [
  {
    id: 'f1',
    weight: 'major',
    at: 'src/invoices/vat.ts:42',
    claim: 'The rate comes from the shop’s country, not the customer’s billing address, so every EU customer is charged the home rate.',
  },
  { id: 'f2', weight: 'minor', at: 'src/invoices/pdf.test.ts', claim: 'Nothing covers a reverse-charge invoice for a business customer.' },
]

const SETTLED =
  'Settled both. The rate now comes from the billing address, with a test for each EU rate and one for a reverse-charge invoice.'

function Exchange() {
  const box = useRef<HTMLDivElement>(null)
  const seen = useSeen(box)
  const { at } = useBeats(seen, 4, 1100)
  return (
    <div className={cx(r.split, r.flip)}>
      <Words
        title={
          <>
            They review each other. <b>You read the outcome.</b>
          </>
        }
        lead="The reviewer’s findings go straight to the lead, and the fixes straight back, round after round until it’s clean. Nothing passes through you on the way."
      />
      <div ref={box} className={r.thread}>
        <p className={r.asked}>
          <span>You asked</span>
          {ASKED}
        </p>
        <div className={r.turns}>
          <div data-in={at >= 1 || undefined}>
            <Round model={CODEX} part="Review" at="3m">
              <Reviewer verdict={Verdict.Changes} findings={FINDINGS} />
            </Round>
          </div>
          <div data-in={at >= 2 || undefined}>
            <Round model={OPUS} at="8m">
              <Markdown source={SETTLED} />
            </Round>
          </div>
          <div data-in={at >= 3 || undefined}>
            <Round model={CODEX} part="Review" at="2m">
              <Reviewer verdict={Verdict.Pass} findings={[]} />
            </Round>
          </div>
          <div data-in={at >= 4 || undefined}>
            <AltharLine>Opened a draft pull request, #{TASK.pr}. It’s ready for you.</AltharLine>
          </div>
        </div>
      </div>
    </div>
  )
}

export function Reviewed({ take }: { take: ReviewTake }) {
  return (
    <section id="review" className={cx(st.scene, r.review)} aria-labelledby="review-h" data-km={KM.review}>
      <div className={st.wrap}>{take === '1' ? <Graph /> : take === '2' ? <Relay /> : take === '3' ? <Arrives /> : <Exchange />}</div>
    </section>
  )
}
