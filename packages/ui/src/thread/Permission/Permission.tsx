import { useEffect, useId, useRef, useState, type ReactNode } from 'react'

import type { Brand } from '../../foundations/brands/brands'
import { Icon } from '../../foundations/Icon/Icon'
import { BrandMark } from '../../foundations/Marks/Marks'
import { Model, type ModelInfo } from '../../primitives/Model/Model'
import { AllowedBy, Decision, PermissionScope, unreachable } from '../../foundations/vocabulary'
import { useControlled } from '../../lib/dom/controlled'
import { cx } from '../../lib/dom/cx'
import { Button } from '../../primitives/Button/Button'
import { Code } from '../../primitives/Code/Code'
import { Field } from '../../primitives/Field/Field'
import { CopyButton } from '../../primitives/CopyButton/CopyButton'
import { Caret, Disclosure, DisclosureTrigger, Fold, type Disclosable } from '../../primitives/Fold/Fold'
import { Select } from '../../primitives/Select/Select'
import { AskAnswered, AskCard, AskFoot, AskNote } from '../../primitives/Ask/Ask'
import s from './Permission.module.css'
import { Rhythm } from '../../lib/dom/rhythm'
import { focusQuietly } from '../../lib/dom/focusQuietly'
import { MOTION, reducedMotion } from '../../lib/motion/motion'

/*
 * ACP permission requests carry options of four kinds: allow once, allow
 * always, reject once, reject always. The agent asks; Althar answers. So a
 * rule saved here is Althar's, and it answers for every agent in the
 * project, whichever runtime it is. Most requests never get here: the
 * project's rules and the lead answer them, and only what the rules keep for
 * you arrives as a card.
 *
 * What an "always" would cover is policy, so it comes from the consumer:
 * the request carries the prefix the engine would save, if any. A card
 * starts on the narrowest scope, this exact command.
 */

export type PermissionAnswer =
  | { decision: Decision.AllowOnce; cmd: string }
  | { decision: Decision.AllowAlways; cmd: string; scope: PermissionScope }
  | { decision: Decision.Deny; cmd: string; note: string }
  | { decision: Decision.DenyAlways; cmd: string; scope: PermissionScope }

/** The answers that keep a rule. */
export type AlwaysDecision = Decision.AllowAlways | Decision.DenyAlways

/** Whether an answer is a no. */
export function refuses(d: Decision): boolean {
  switch (d) {
    case Decision.AllowOnce:
    case Decision.AllowAlways:
      return false
    case Decision.Deny:
    case Decision.DenyAlways:
      return true
    default:
      return unreachable(d)
  }
}

/** Who answered a request before you did. */
export type AnsweredBy = { by: AllowedBy.Rule; /** The rule, as it is written. */ rule: string } | { by: AllowedBy.Lead; lead: ModelInfo }

export interface PermissionRequest {
  id: string
  /** What it wants to do, in a sentence. */
  what: string
  cmd: string
  /** Why it asks, in its own words. */
  why?: string
  /**
   * Where the rules keep it for the person whatever else would answer: why no
   * "always allow" is offered, and a way out, in the consumer's words. Said
   * under the answers.
   */
  held?: ReactNode
  /** For a call that waits while the person is away: how long, and where else it reached them. */
  waited?: ReactNode
  /** The model asking. */
  agent?: ModelInfo
  /** The step it is on. */
  step?: string
  /** The start of the command an "always" would cover, as the consumer's rules would save it: `bun test`. Without it, that scope is not offered. */
  prefix?: string
  /** What the request is a kind of, as the scope of an "always": anything that reaches staging. Without it, that scope is not offered. */
  kind?: string
  /** The answers the agent offers, in its order; an ACP request names its own. Without them: allow once, allow always, deny. */
  offers?: readonly Decision[]
  /**
   * The scopes each "always" offers, as the consumer's rules would hold to
   * them: an always-allow that something else overrides offers none. Without
   * it, every scope the request carries. An always with no scope isn't
   * offered.
   */
  scopes?: Partial<Record<AlwaysDecision, readonly PermissionScope[]>>
  /**
   * What can't be undone (ADR-097): the card says so, the action on its
   * button, what can't be taken back in one line, the words it would post and
   * where the call goes; its answers are Not now and the action. No
   * "always": it asks each time.
   */
  irreversible?: IrreversibleWords
}

/** Where a call that can't be undone goes: one of the person's MCP servers, by name and mark, and its tool; or a command. */
export type IrreversibleThrough = { server: string; brand?: Brand; tool: string } | { command: string }

/** What a card that can't be undone says. */
export interface IrreversibleWords {
  /** The action, as its button says it: Merge #635. */
  verb: string
  /** What it did, once allowed: Merged #635. */
  done: string
  /** What can't be taken back, in one line. */
  stays: string
  /** The words it would post, for one that speaks for the person. */
  words?: string
  through: IrreversibleThrough
}

/** How the scopes of an "always" read as choices: this exact command, and commands starting a prefix. A kind is its own words. */
export interface ScopeWords {
  exact: string
  prefix: (prefix: string) => string
}

/** The scopes an "always" offers for a request, with their words, narrowest first: this command, then how it starts, then its kind, as far as the request carries them and the consumer allows. */
export function scopeChoices(
  request: Pick<PermissionRequest, 'prefix' | 'kind' | 'scopes'>,
  decision: AlwaysDecision,
  words: ScopeWords,
): { value: PermissionScope; label: string }[] {
  const carried = [
    { value: PermissionScope.Exact, label: words.exact },
    ...(request.prefix ? [{ value: PermissionScope.Prefix, label: words.prefix(request.prefix) }] : []),
    ...(request.kind ? [{ value: PermissionScope.Kind, label: request.kind }] : []),
  ]
  const allowed = request.scopes?.[decision]
  return allowed === undefined ? carried : carried.filter((choice) => allowed.includes(choice.value))
}

/** The scopes an "always" offers for a request, narrowest first. */
export function scopesFor(request: Pick<PermissionRequest, 'prefix' | 'kind' | 'scopes'>, decision: AlwaysDecision): PermissionScope[] {
  return scopeChoices(request, decision, { exact: '', prefix: () => '' }).map((choice) => choice.value)
}

/** The answers a card offers: the request's own, less an "always" with no scope to keep it by. */
export function offersFor(request: Pick<PermissionRequest, 'offers' | 'prefix' | 'kind' | 'scopes'>): Decision[] {
  return (request.offers ?? OFFERS).filter((d) => {
    switch (d) {
      case Decision.AllowOnce:
      case Decision.Deny:
        return true
      case Decision.AllowAlways:
      case Decision.DenyAlways:
        return scopesFor(request, d).length > 0
      default:
        return unreachable(d)
    }
  })
}

export interface PermissionText {
  kicker: string
  /** The command asked for, as the name of its block, which scrolls where it is long. */
  command: string
  position: (pos: number, total: number) => string
  legend: string
  /** Each answer, as an option. */
  option: Record<Decision, string>
  /** Each answer, once given. */
  decided: Record<Decision, string>
  scopeLabel: string
  /** The same, for never allow. */
  neverScopeLabel: string
  prefixOption: (prefix: string) => string
  prefixSaid: (prefix: ReactNode) => ReactNode
  exact: string
  inProject: (project: string) => string
  savedTo: (project: string) => string
  instead: string
  insteadPlaceholder: string
  allow: string
  deny: string
  allowAll: (n: number) => string
  keys: (n: number) => string
  undo: string
  stackDone: (allowed: number, denied: number) => string
  allowedCount: (n: number) => string
  allowedWho: (byRules: number, byLead: number, project: string) => string
  /** After an answer someone else gave. */
  answeredByRule: (rule: string) => string
  answeredByLead: string
  /** The kicker of a card that can't be undone. */
  irreversible: string
  /** Its no, on the button and once said. */
  notNow: string
  notNowSaid: string
}

export const permissionText: PermissionText = {
  kicker: 'Needs your permission',
  command: 'The command, in full',
  position: (pos, total) => `${pos} of ${total}`,
  legend: 'Your answer',
  option: {
    [Decision.AllowOnce]: 'Yes, this once',
    [Decision.AllowAlways]: 'Yes, and always allow',
    [Decision.Deny]: 'No, and say what to do instead',
    [Decision.DenyAlways]: 'No, and never allow',
  },
  decided: {
    [Decision.AllowOnce]: 'Allowed once',
    [Decision.AllowAlways]: 'Allowed always',
    [Decision.Deny]: 'Denied',
    [Decision.DenyAlways]: 'Denied always',
  },
  scopeLabel: 'What to always allow',
  neverScopeLabel: 'What to never allow',
  prefixOption: (p) => `commands starting “${p}”`,
  prefixSaid: (p) => <>commands starting {p}</>,
  exact: 'this exact command',
  inProject: (project) => `in ${project}`,
  savedTo: (project) => `saved to ${project} rules`,
  instead: 'What to do instead',
  insteadPlaceholder: 'Say what to do instead',
  allow: 'Allow',
  deny: 'Deny',
  allowAll: (n) => `Allow all ${n}`,
  keys: (n) => `1–${n} to choose`,
  undo: 'Undo',
  stackDone: (allowed, denied) => `Allowed ${allowed}${denied > 0 ? `, denied ${denied}` : ''}`,
  allowedCount: (n) => `Allowed ${n} requests`,
  allowedWho: (rules, lead, project) =>
    [rules > 0 && `${rules} by ${project}’s rules`, lead > 0 && `${lead} by the lead`].filter(Boolean).join(', '),
  answeredByRule: (rule) => `by ${rule}`,
  answeredByLead: 'by the lead',
  irreversible: 'Can’t be undone',
  notNow: 'Not now',
  notNowSaid: 'Not now.',
}

const OFFERS: readonly Decision[] = [Decision.AllowOnce, Decision.AllowAlways, Decision.Deny]

/** How far an "always" reaches, in words. */
export function scopeSaid(scope: PermissionScope, request: Pick<PermissionRequest, 'prefix' | 'kind'>, t: PermissionText): ReactNode {
  switch (scope) {
    case PermissionScope.Prefix:
      return request.prefix ? t.prefixSaid(<Code>{request.prefix}</Code>) : t.exact
    case PermissionScope.Exact:
      return t.exact
    case PermissionScope.Kind:
      return request.kind ?? t.exact
    default:
      return unreachable(scope)
  }
}

type Phase = null | 'beat' | 'out' | 'outNo'

/**
 * Whether a card takes focus as it first shows, on the answer picked, so
 * Enter gives it at once: always, where the person was brought to it; `idle`
 * only while focus is nowhere else, so typing in another field never is.
 */
export type PermissionFocus = boolean | 'idle'

/** Focus is on the page itself, with no dialog open and no text selected: nothing the person is at that a card would take focus from. */
const focusIsIdle = () =>
  (document.activeElement === null || document.activeElement === document.body) &&
  document.querySelector('dialog[open], [aria-modal="true"]') === null &&
  (window.getSelection()?.isCollapsed ?? true)

interface CardProps extends PermissionRequest {
  project: string
  defaultDecision?: Decision
  defaultScope?: PermissionScope
  pos?: number
  total?: number
  phase: Phase
  focusOnMount?: PermissionFocus
  onAnswer: (a: PermissionAnswer) => void
  onAll?: () => void
  t: PermissionText
}

function Card({
  what,
  cmd,
  why,
  held,
  waited,
  agent,
  step,
  prefix,
  kind,
  offers: asked,
  scopes: allowed,
  irreversible,
  project,
  defaultDecision,
  defaultScope = PermissionScope.Exact,
  pos = 1,
  total = 1,
  phase,
  focusOnMount = false,
  onAnswer,
  onAll,
  t,
}: CardProps) {
  const offers = offersFor({ prefix, kind, ...(asked ? { offers: asked } : {}), ...(allowed ? { scopes: allowed } : {}) })
  const [pick, setPick] = useState<Decision>(
    defaultDecision !== undefined && offers.includes(defaultDecision) ? defaultDecision : (offers[0] ?? Decision.AllowOnce),
  )
  const [scope, setScope] = useState(defaultScope)
  const [note, setNote] = useState('')
  const name = useId()
  const title = useId()
  const noteField = useRef<HTMLInputElement>(null)
  const form = useRef<HTMLFormElement>(null)
  const denying = pick === Decision.Deny
  const no = refuses(pick)

  useEffect(() => {
    if (denying) focusQuietly(noteField.current)
  }, [denying])

  // Once, as it first shows: on the answer picked, so Enter gives it. Just after the commit, as AskAnswered focuses.
  const takes = useRef(focusOnMount)
  useEffect(() => {
    const how = takes.current
    if (!how) return
    let live = true
    queueMicrotask(() => {
      if (!live || (how === 'idle' && !focusIsIdle())) return
      focusQuietly(form.current?.querySelector<HTMLInputElement>('input[type="radio"]:checked'))
    })
    return () => {
      live = false
    }
  }, [])

  /* narrowest first: this command, then what the consumer says an always would cover; one that can't be kept by the scope picked keeps its narrowest */
  const choicesOf = (d: AlwaysDecision) =>
    scopeChoices({ prefix, kind, ...(allowed ? { scopes: allowed } : {}) }, d, { exact: t.exact, prefix: t.prefixOption })
  const scopeOf = (d: AlwaysDecision) => {
    const offered = choicesOf(d).map((choice) => choice.value)
    return offered.includes(scope) ? scope : (offered[0] ?? PermissionScope.Exact)
  }

  const answer = (): PermissionAnswer => {
    switch (pick) {
      case Decision.AllowOnce:
        return { decision: pick, cmd }
      case Decision.AllowAlways:
        return { decision: pick, cmd, scope: scopeOf(pick) }
      case Decision.Deny:
        return { decision: pick, cmd, note }
      case Decision.DenyAlways:
        return { decision: pick, cmd, scope: scopeOf(pick) }
      default:
        return unreachable(pick)
    }
  }

  /* what an always keeps: a choice where there are several, said where it reaches past this command, nothing where it is only this command */
  const scopeLine = (d: AlwaysDecision) => {
    const offered = choicesOf(d)
    if (offered.length > 1)
      return (
        <span className={s.scopeLine}>
          <Select
            variant="filled"
            label={d === Decision.AllowAlways ? t.scopeLabel : t.neverScopeLabel}
            value={scopeOf(d)}
            options={offered}
            onChange={(next) => {
              setScope(next)
              setPick(d)
            }}
          />
          <span>{t.inProject(project)}</span>
        </span>
      )
    const [only] = offered
    if (only === undefined || only.value === PermissionScope.Exact) return null
    return (
      <span className={s.scopeLine}>
        <span className={s.scopeOnly}>{scopeSaid(only.value, { prefix, kind }, t)}</span>
        <span>{t.inProject(project)}</span>
      </span>
    )
  }

  if (irreversible !== undefined)
    return (
      <IrreversibleCard
        words={irreversible}
        what={what}
        agent={agent}
        step={step}
        pos={pos}
        total={total}
        phase={phase}
        focusOnMount={focusOnMount}
        onAnswer={(decision) => onAnswer(decision === Decision.AllowOnce ? { decision, cmd } : { decision, cmd, note: '' })}
        onAll={onAll}
        waited={waited}
        t={t}
      />
    )

  return (
    <AskCard
      icon="lock"
      kickerId={title}
      kicker={
        <>
          {t.kicker}
          {total > 1 && <span className={s.pos}> · {t.position(pos, total)}</span>}
        </>
      }
      who={
        (step || agent) && (
          <>
            {step && <span>{step} ·</span>}
            {agent && <Model model={agent} short />}
          </>
        )
      }
      what={what}
      className={cx(s.card, phase && s[phase])}
    >
      <div className={s.cmd}>
        <span className={s.prompt} aria-hidden="true">
          $
        </span>
        <code className={s.cmdText} tabIndex={0} aria-label={t.command}>
          {cmd}
        </code>
        <CopyButton ghost value={cmd} className={s.copy} />
      </div>
      {why && <p className={s.why}>{why}</p>}
      <form
        ref={form}
        aria-labelledby={title}
        onSubmit={(e) => {
          e.preventDefault()
          if (!phase) onAnswer(answer())
        }}
        onKeyDown={(e) => {
          const target = e.target
          // A key held down repeats: once a card is answered the next takes focus, and it must wait for a fresh press.
          if (e.key === 'Enter' && e.repeat) {
            e.preventDefault()
            return
          }
          if (phase || e.defaultPrevented || (target instanceof HTMLInputElement && target.type === 'text')) return
          // Enter on a choice gives it, as the button says: not every engine submits a form from a radio. A field and a button do on their own.
          if (e.key === 'Enter' && target instanceof HTMLInputElement && target.type === 'radio') {
            if (e.nativeEvent.isComposing || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return
            e.preventDefault()
            e.currentTarget.requestSubmit()
            return
          }
          const d = offers[Number(e.key) - 1]
          if (d) {
            e.preventDefault()
            setPick(d)
          }
        }}
      >
        <fieldset className={s.options}>
          <legend className={s.legend}>{t.legend}</legend>
          {offers.map((d, i) => (
            <div key={d} className={cx(s.option, pick === d && s.on)}>
              <label className={s.optionLabel}>
                <input type="radio" name={name} className={s.radio} checked={pick === d} onChange={() => setPick(d)} />
                <span className={s.key} aria-hidden="true">
                  {i + 1}
                </span>
                <span>{t.option[d]}</span>
              </label>
              {(d === Decision.AllowAlways || d === Decision.DenyAlways) && scopeLine(d)}
              {d === Decision.Deny && denying && (
                <Field
                  ref={noteField}
                  className={s.note}
                  value={note}
                  onChange={(e) => setNote(e.target.value)}
                  aria-label={t.instead}
                  placeholder={t.insteadPlaceholder}
                />
              )}
            </div>
          ))}
        </fieldset>
        {waited && (
          <p className={s.waited}>
            <Icon name="clock" size={12} />
            <span>{waited}</span>
          </p>
        )}
        {held && <p className={s.why}>{held}</p>}
        <AskFoot>
          <Button type="submit" variant="signal" kbd="↵">
            {no ? t.deny : t.allow}
          </Button>
          {total > 1 && onAll && (
            <Button variant="quiet" onClick={onAll}>
              {t.allowAll(total - pos + 1)}
            </Button>
          )}
          <span className={s.keys} aria-hidden="true">
            {t.keys(offers.length)}
          </span>
        </AskFoot>
      </form>
    </AskCard>
  )
}

/** Where a call that can't be undone goes, quietly: the server's mark, its name and the tool; or the command. */
function Through({ through }: { through: IrreversibleThrough }) {
  if ('command' in through)
    return (
      <code className={s.throughCommand} tabIndex={0}>
        {through.command}
      </code>
    )
  return (
    <span className={s.through}>
      {through.brand === undefined ? <Icon name="plug" size={11} /> : <BrandMark brand={through.brand} size={11} />}
      {through.server}
      <span className={s.tool}>{through.tool}</span>
    </span>
  )
}

/** The card of what can't be undone: the action, what can't be taken back, the words it would post, where it goes; Not now or the action. */
function IrreversibleCard({
  words,
  what,
  agent,
  step,
  pos,
  total,
  phase,
  focusOnMount,
  onAnswer,
  onAll,
  waited,
  t,
}: {
  words: IrreversibleWords
  what: string
  agent: ModelInfo | undefined
  step: string | undefined
  pos: number
  total: number
  phase: Phase
  focusOnMount: PermissionFocus
  onAnswer: (decision: Decision.AllowOnce | Decision.Deny) => void
  onAll: (() => void) | undefined
  /** How long it has waited, and where else it reached the person. */
  waited: ReactNode
  t: PermissionText
}) {
  const act = useRef<HTMLButtonElement>(null)
  const takes = useRef(focusOnMount)
  useEffect(() => {
    const how = takes.current
    if (!how) return
    let live = true
    queueMicrotask(() => {
      if (live && (how !== 'idle' || focusIsIdle())) focusQuietly(act.current)
    })
    return () => {
      live = false
    }
  }, [])
  return (
    <AskCard
      icon="lock"
      kicker={
        <>
          {t.irreversible}
          {total > 1 && <span className={s.pos}> · {t.position(pos, total)}</span>}
        </>
      }
      who={
        (step || agent) && (
          <>
            {step && <span>{step} ·</span>}
            {agent && <Model model={agent} short />}
          </>
        )
      }
      what={what}
      className={cx(s.card, phase && s[phase])}
    >
      <p className={s.stays}>{words.stays}</p>
      {words.words !== undefined && <blockquote className={s.words}>{words.words}</blockquote>}
      <p className={s.from}>
        <Through through={words.through} />
      </p>
      {waited && (
        <p className={s.waited}>
          <Icon name="clock" size={12} />
          <span>{waited}</span>
        </p>
      )}
      <AskFoot>
        <Button variant="quiet" disabled={phase !== null} onClick={() => onAnswer(Decision.Deny)}>
          {t.notNow}
        </Button>
        <Button ref={act} variant="signal" kbd="↵" disabled={phase !== null} onClick={() => onAnswer(Decision.AllowOnce)}>
          {words.verb}
        </Button>
        {total > 1 && onAll && (
          <Button variant="quiet" onClick={onAll}>
            {t.allowAll(total - pos + 1)}
          </Button>
        )}
      </AskFoot>
    </AskCard>
  )
}

/*
 * Answering: the answer goes out at once; then a yes beats once in violet
 * and the card folds to its answer, and a no just steps aside. The motion
 * is only the card's: if it goes away mid-way, nothing is lost. With less
 * motion there is nothing to wait for, so it goes at once.
 */
const BEAT = 420
const OUT = MOTION.exit.duration
function useExit() {
  const [phase, setPhase] = useState<Phase>(null)
  const timers = useRef<number[]>([])
  useEffect(() => () => timers.current.forEach((x) => window.clearTimeout(x)), [])
  const later = (f: () => void, ms: number) => timers.current.push(window.setTimeout(f, ms))
  const leave = (denied: boolean, done: () => void) => {
    const finish = () => {
      setPhase(null)
      done()
    }
    if (reducedMotion()) finish()
    else if (denied) {
      setPhase('outNo')
      later(finish, OUT)
    } else {
      setPhase('beat')
      later(() => setPhase('out'), BEAT)
      later(finish, BEAT + OUT)
    }
  }
  return [phase, leave] as const
}

function By({ who, t }: { who: AnsweredBy; t: PermissionText }) {
  switch (who.by) {
    case AllowedBy.Rule:
      return <AskNote>· {t.answeredByRule(who.rule)}</AskNote>
    case AllowedBy.Lead:
      return (
        <AskNote>
          · {t.answeredByLead} <Model model={who.lead} short />
        </AskNote>
      )
    default:
      return unreachable(who)
  }
}

/** What follows an answer once given: the command, its scope, or its note. */
function Said({
  answer,
  request,
  project,
  t,
}: {
  answer: PermissionAnswer
  request: PermissionRequest
  project: string
  t: PermissionText
}) {
  switch (answer.decision) {
    case Decision.AllowOnce:
      return <AskNote code>{answer.cmd}</AskNote>
    case Decision.Deny:
      return <AskNote code>{answer.note || answer.cmd}</AskNote>
    case Decision.AllowAlways:
    case Decision.DenyAlways:
      return (
        <AskNote>
          · {scopeSaid(answer.scope, request, t)} · {t.savedTo(project)}
        </AskNote>
      )
    default:
      return unreachable(answer)
  }
}

export type PermissionProps = PermissionRequest & {
  /** The project whose rules an "always" answer is saved to. */
  project: string
  /** The answer, when the consumer holds it: null for not yet answered. */
  answer?: PermissionAnswer | null
  /** Start already answered, when the component holds the answer: from history. */
  defaultAnswer?: PermissionAnswer | null
  /** It was answered before you did, by a rule or the lead. Shown without Undo. */
  answeredBy?: AnsweredBy
  /** The answer picked before you pick one. Allow once, unless told. */
  defaultDecision?: Decision
  /** How far an "always" reaches before you choose. This exact command, unless told. */
  defaultScope?: PermissionScope
  /** Take focus as it first shows, so Enter answers it: always where the person was brought to it, `idle` only while nothing else has focus. */
  focusOnMount?: PermissionFocus
  /** You answered. Called at once; the card's motion follows. */
  onAnswer?: (answer: PermissionAnswer) => void
  /** Take the answer back. Without it there is no Undo, as when the agent has already acted on it. */
  onUndo?: (answer: PermissionAnswer) => void
  className?: string
  text?: Partial<PermissionText>
}

/** One request, answerable in place. Once answered it folds to a line saying what was said, with Undo when the consumer can take it back. */
export function Permission({
  answer: answerProp,
  defaultAnswer = null,
  answeredBy,
  defaultDecision,
  defaultScope,
  focusOnMount,
  onAnswer,
  onUndo,
  project,
  className,
  text,
  ...request
}: PermissionProps) {
  const t = { ...permissionText, ...text }
  const [answer, setAnswer] = useControlled<PermissionAnswer | null>(answerProp, defaultAnswer)
  /* the answer given here, held on the card until its motion is done */
  const [leaving, setLeaving] = useState<PermissionAnswer | null>(null)
  const [answeredHere, setAnsweredHere] = useState(false)
  const [phase, leave] = useExit()
  if (answer && !leaving) {
    return (
      <AskAnswered
        className={className}
        denied={refuses(answer.decision)}
        said={
          request.irreversible === undefined
            ? t.decided[answer.decision]
            : refuses(answer.decision)
              ? t.notNowSaid
              : request.irreversible.done
        }
        onUndo={
          answeredBy || !onUndo
            ? undefined
            : () => {
                setAnsweredHere(false)
                setAnswer(null)
                onUndo(answer)
              }
        }
        undo={t.undo}
        focusOnMount={answeredHere}
      >
        {request.irreversible === undefined && <Said answer={answer} request={request} project={project} t={t} />}
        {answeredBy && <By who={answeredBy} t={t} />}
      </AskAnswered>
    )
  }
  return (
    <div className={className}>
      <Card
        {...request}
        project={project}
        defaultDecision={defaultDecision}
        defaultScope={defaultScope}
        phase={phase}
        focusOnMount={focusOnMount}
        t={t}
        onAnswer={(a) => {
          onAnswer?.(a)
          setLeaving(a)
          setAnsweredHere(true)
          leave(refuses(a.decision), () => {
            setLeaving(null)
            setAnswer(a)
          })
        }}
      />
    </div>
  )
}

export interface PermissionsProps {
  items: readonly PermissionRequest[]
  project: string
  /** Each answer, as it is given. */
  onAnswer?: (request: PermissionRequest, answer: PermissionAnswer) => void
  /** Take every answer in the stack back, one call each. Without it there is no Undo. */
  onUndo?: (request: PermissionRequest, answer: PermissionAnswer) => void
  /** The first card takes focus as it shows, as a lone card's does; each card after one answered here takes it while nothing else has. */
  focusOnMount?: PermissionFocus
  className?: string
  text?: Partial<PermissionText>
}

/**
 * Several waiting at once, as a stack: one at a time, the rest showing
 * underneath, so you know how many are coming. A stack forms only when steps
 * run side by side; each answer still goes back to its own agent. Requests
 * are followed by id, so one that arrives or is answered elsewhere does not
 * shift the others. Allow all allows each once, never always, and the card
 * in front beats once for all of them. A stack of one folds as one card
 * does.
 */
export function Permissions({ items, project, onAnswer, onUndo, focusOnMount, className, text }: PermissionsProps) {
  const t = { ...permissionText, ...text }
  const [answers, setAnswers] = useState<ReadonlyMap<string, PermissionAnswer>>(new Map())
  const [answeredHere, setAnsweredHere] = useState(false)
  const [phase, leave] = useExit()
  /* the card on screen stays until its motion is done, even though its answer is recorded */
  const [leavingId, setLeavingId] = useState<string | null>(null)
  const waiting = items.filter((it) => !answers.has(it.id) || it.id === leavingId)
  const current = waiting[0]
  const record = (next: ReadonlyMap<string, PermissionAnswer>, id: string, denied: boolean) => {
    setAnswers(next)
    setAnsweredHere(true)
    setLeavingId(id)
    leave(denied, () => setLeavingId(null))
  }

  if (!current) {
    const given = items.flatMap((it) => {
      const a = answers.get(it.id)
      return a ? [[it, a] as const] : []
    })
    const denied = given.filter(([, a]) => refuses(a.decision)).length
    const [only] = given
    if (only && given.length === 1 && items.length === 1) {
      const [it, a] = only
      return (
        <AskAnswered
          className={className}
          denied={refuses(a.decision)}
          said={t.decided[a.decision]}
          undo={t.undo}
          focusOnMount={answeredHere}
          onUndo={
            onUndo &&
            (() => {
              onUndo(it, a)
              setAnswers(new Map())
              setAnsweredHere(false)
            })
          }
        >
          <Said answer={a} request={it} project={project} t={t} />
        </AskAnswered>
      )
    }
    return (
      <AskAnswered
        className={className}
        said={t.stackDone(given.length - denied, denied)}
        undo={t.undo}
        focusOnMount={answeredHere}
        onUndo={
          onUndo &&
          (() => {
            given.forEach(([it, a]) => onUndo(it, a))
            setAnswers(new Map())
            setAnsweredHere(false)
          })
        }
      />
    )
  }
  const pos = items.length - waiting.length + 1
  const peeks = Math.min(waiting.length - 1, 2)
  return (
    <div className={cx(s.stack, className)} style={{ paddingBottom: peeks * 7 }}>
      <Card
        key={current.id}
        {...current}
        project={project}
        pos={pos}
        total={items.length}
        phase={current.id === leavingId ? phase : null}
        focusOnMount={answeredHere ? 'idle' : focusOnMount}
        t={t}
        onAnswer={(a) => {
          onAnswer?.(current, a)
          record(new Map(answers).set(current.id, a), current.id, refuses(a.decision))
        }}
        onAll={() => {
          const next = new Map(answers)
          for (const it of waiting) {
            const a: PermissionAnswer = { decision: Decision.AllowOnce, cmd: it.cmd }
            next.set(it.id, a)
            onAnswer?.(it, a)
          }
          record(next, current.id, false)
        }}
      />
      {[0, 1].map((k) => (
        <i
          key={k}
          aria-hidden="true"
          className={cx(s.peek, k >= peeks && s.gone)}
          style={{ bottom: Math.max(peeks - k - 1, 0) * 7, left: 10 * (k + 1), right: 10 * (k + 1), zIndex: 2 - k }}
        />
      ))}
    </div>
  )
}

export type AllowedItem = { id: string; /** The step it came from, where there are steps to tell apart. */ step?: string; cmd: string } & (
  | { by: AllowedBy.Rule; /** The rule that allowed it. */ rule: string }
  | { by: AllowedBy.Lead; /** The lead that allowed it, and why. */ lead: ModelInfo; why: string }
)

function Who({ item }: { item: AllowedItem }) {
  switch (item.by) {
    case AllowedBy.Rule:
      return <>{item.rule}</>
    case AllowedBy.Lead:
      return (
        <>
          <Model model={item.lead} short />: {item.why}
        </>
      )
    default:
      return unreachable(item)
  }
}

export interface AllowedProps extends Disclosable {
  items: readonly AllowedItem[]
  project: string
  text?: Partial<PermissionText>
}

/** What was allowed without you: one quiet line, which opens to each request and who said yes. Nothing here waited on you. */
export function Allowed({ items, project, text, ...disclosure }: AllowedProps) {
  const t = { ...permissionText, ...text }
  const rules = items.filter((it) => it.by === AllowedBy.Rule).length
  return (
    <Disclosure {...disclosure} rhythm={Rhythm.Allowed}>
      <DisclosureTrigger>
        <button type="button" className={s.allowedRow}>
          <Icon name="lock" size={11} />
          <span className={s.said}>{t.allowedCount(items.length)}</span>
          <span className={s.saidNote}>· {t.allowedWho(rules, items.length - rules, project)}</span>
          <span className={s.rule} aria-hidden="true" />
          <Caret />
        </button>
      </DisclosureTrigger>
      <Fold>
        <ul className={s.allowedList}>
          {items.map((it) => (
            <li key={it.id} className={it.step === undefined ? s.noStep : undefined}>
              {it.step !== undefined && <span className={s.allowedStep}>{it.step}</span>}
              <code className={s.allowedCmd}>{it.cmd}</code>
              <span className={s.allowedBy}>
                <Who item={it} />
              </span>
            </li>
          ))}
        </ul>
      </Fold>
    </Disclosure>
  )
}
