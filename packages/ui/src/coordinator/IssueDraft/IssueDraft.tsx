import { useEffect, useId, useRef, useState, type ComponentPropsWithRef, type ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import { inOrder } from '../../lib/dom/inOrder'
import type { Brand } from '../../foundations/brands/brands'
import { BrandMark } from '../../foundations/Marks/Marks'
import { IssueDraftState, unreachable } from '../../foundations/vocabulary'
import { cx } from '../../lib/dom/cx'
import { forgetHalfWritten, halfWritten, useHalfWritten } from '../../lib/dom/halfWritten'
import type { RootProps } from '../../lib/dom/props'
import { useRefocus } from '../../lib/dom/refocus'
import { Rhythm } from '../../lib/dom/rhythm'
import { safeHref } from '../../lib/dom/safeHref'
import { Button } from '../../primitives/Button/Button'
import { Field, FieldArea, FieldError } from '../../primitives/Field/Field'
import { Heading, type HeadingLevel } from '../../primitives/Heading/Heading'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Problem } from '../../primitives/Problem/Problem'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import s from './IssueDraft.module.css'

/*
 * An issue the coordinator drafted on one of your trackers, as a card in its
 * thread, with what else it is filed with (its project, milestone, assignee)
 * beside its priority and labels. Nothing reaches the tracker until you file
 * it: you can change it first, or throw it away; or file this one and every
 * later one at once. Filed, it may wait before its tracker is asked: its
 * turn behind another on the same account, or the time the tracker said to
 * wait until; you can still throw it away meanwhile, and nothing is sent. If
 * filing fails the card says why and can be filed again. Filed or discarded, it folds to a line: the issue's key and link,
 * and what its tracker left off; or that it was thrown away. One filed at
 * once, without asking, says so, and you can ask to be asked first.
 */

export type IssueDraftText = Words['kit']['coordinator']['issueDraft']

export const issueDraftText: IssueDraftText = words.kit.coordinator.issueDraft

export interface IssueDraftEdit {
  title: string
  body: string
  labels: readonly string[]
}

export type IssueDraftProps = RootProps<
  'article',
  {
    /** The tracker's mark and name: Brand.Linear, 'Linear'. */
    mark: Brand
    source: string
    /** Where on the tracker it goes: a team, a project, a list on a board, a repository. */
    container: string
    title: string
    /** Markdown, as text. */
    body: string
    /** The body drawn, where the consumer draws Markdown; the plain text otherwise. */
    bodyView?: ReactNode
    labels: readonly string[]
    /** The priority it is filed with, in the tracker's word: Low. */
    priority?: string
    /** What else it is filed with, a phrase each in the tracker's words: Project: Q4 launch, Milestone: Beta. */
    details?: readonly string[]
    /** Once filed, what its tracker left off, a line each: a label it hasn't, a field it refused. */
    leftOff?: readonly string[]
    /** Filed at once, without asking: its line says it can ask first next time. */
    direct?: boolean
    state: IssueDraftState
    /** Why it wasn't filed, while it stands failed; or why it may have been, while uncertain. */
    error?: string
    /** While it waits, the time its tracker said to wait until, as a clock says it: 14:05. */
    waitingUntil?: string
    /** The issue, once filed: its key, and its link. */
    issue?: { key: string; href: string }
    /** File it, or file it again after it failed or may have. */
    onFile?: () => void
    /** Save what the person changed in the edit form. */
    onChange?: (edit: IssueDraftEdit) => void
    onDiscard?: () => void
    /** File it, and every later issue, at once. Without it, no such link. */
    onAlwaysAtOnce?: () => void
    /** On one filed at once: have each later issue wait on its card. Without it, no such link. */
    onAlwaysAsk?: () => void
    /** A save is under way: the form's save button shows it. */
    saving?: boolean
    /** The change that was being saved didn't go through: the form stays, on what the person wrote. */
    refused?: boolean
    headingLevel?: HeadingLevel
    /** What is half written in it is kept under this name while it isn't drawn, its own among every card's. */
    memory?: string
    text?: Partial<IssueDraftText>
  }
>

/* A body this long, in characters or lines, is folded to a few lines until asked for. */
const LONG_CHARS = 360
const LONG_LINES = 6

/* The labels field holds them as one line; commas part them. */
const parseLabels = (line: string) =>
  line
    .split(',')
    .map((label) => label.trim())
    .filter(Boolean)

export function IssueDraft({
  mark,
  source,
  container,
  title,
  body,
  bodyView,
  labels,
  priority,
  details = [],
  leftOff = [],
  direct = false,
  state,
  error,
  waitingUntil,
  issue,
  onFile,
  onChange,
  onDiscard,
  onAlwaysAtOnce,
  onAlwaysAsk,
  memory,
  saving = false,
  refused = false,
  headingLevel = 3,
  text,
  ref,
  className,
  ...rest
}: IssueDraftProps) {
  const t = { ...issueDraftText, ...text }
  /* when it folds under the button you pressed, focus goes to the line it folds to */
  const line = useRef<HTMLElement>(null)
  useRefocus(!folds(state), line)
  const setLine = (node: HTMLElement | null) => {
    line.current = node
    if (typeof ref === 'function') ref(node)
    else if (ref) ref.current = node
  }
  switch (state) {
    case IssueDraftState.Filed: {
      const href = safeHref(issue?.href)
      return (
        <article
          ref={setLine}
          tabIndex={-1}
          className={cx(s.line, leftOff.length > 0 && s.lineWraps, className)}
          data-rhythm={Rhythm.Fold}
          {...rest}
        >
          <BrandMark brand={mark} size={12} className={s.lineMark} />
          <span className={s.said}>
            {inOrder(
              t.filed(
                source,
                href ? (
                  <a className={s.key} href={href} target="_blank" rel="noreferrer">
                    {issue?.key}
                    <VisuallyHidden> {t.newTab}</VisuallyHidden>
                  </a>
                ) : (
                  <span className={s.key}>{issue?.key}</span>
                ),
              ),
            )}
          </span>
          <span className={s.lineTitle}>{title}</span>
          {direct && onAlwaysAsk && (
            <LinkButton className={s.lineAsk} onClick={onAlwaysAsk}>
              {t.alwaysAsk}
            </LinkButton>
          )}
          {leftOff.length > 0 && (
            <span className={s.leftOff}>
              {t.leftOff} {leftOff.join(' ')}
            </span>
          )}
        </article>
      )
    }
    case IssueDraftState.Discarded:
      return (
        <article ref={setLine} tabIndex={-1} className={cx(s.line, className)} data-rhythm={Rhythm.Fold} {...rest}>
          <BrandMark brand={mark} size={12} className={s.lineMark} />
          <span className={s.said}>{t.discarded}</span>
          <span className={cx(s.lineTitle, s.struck)}>{title}</span>
        </article>
      )
    case IssueDraftState.Pending:
    case IssueDraftState.Waiting:
    case IssueDraftState.Filing:
    case IssueDraftState.Failed:
    case IssueDraftState.Uncertain:
      return (
        <DraftCard
          root={{ ...rest, ref, className }}
          draft={{ mark, source, container, title, body, bodyView, labels, priority, details, error, waitingUntil }}
          state={state}
          onFile={onFile}
          onChange={onChange}
          onDiscard={onDiscard}
          onAlwaysAtOnce={onAlwaysAtOnce}
          {...(memory === undefined ? {} : { memory })}
          saving={saving}
          refused={refused}
          headingLevel={headingLevel}
          t={t}
        />
      )
    default:
      return unreachable(state)
  }
}

function folds(state: IssueDraftState) {
  switch (state) {
    case IssueDraftState.Filed:
    case IssueDraftState.Discarded:
      return true
    case IssueDraftState.Pending:
    case IssueDraftState.Waiting:
    case IssueDraftState.Filing:
    case IssueDraftState.Failed:
    case IssueDraftState.Uncertain:
      return false
    default:
      return unreachable(state)
  }
}

interface CardProps {
  root: ComponentPropsWithRef<'article'>
  draft: Pick<
    IssueDraftProps,
    'mark' | 'source' | 'container' | 'title' | 'body' | 'bodyView' | 'labels' | 'priority' | 'details' | 'error' | 'waitingUntil'
  >
  state: IssueDraftState
  onFile?: () => void
  onChange?: (edit: IssueDraftEdit) => void
  onDiscard?: () => void
  onAlwaysAtOnce?: () => void
  memory?: string
  saving: boolean
  refused: boolean
  headingLevel: HeadingLevel
  t: IssueDraftText
}

/** The draft before it is filed: what it says, and the buttons that file it, change it, or throw it away. */
function DraftCard({
  root,
  draft,
  state,
  onFile,
  onChange,
  onDiscard,
  onAlwaysAtOnce,
  memory,
  saving,
  refused,
  headingLevel,
  t,
}: CardProps) {
  const { mark, source, container, title, body, bodyView, labels, priority, details = [], error, waitingUntil } = draft
  const quiet = [...(priority ? [t.prioritised(priority)] : []), ...details, ...(labels.length > 0 ? [t.labelled(labels)] : [])]
  const { className, ...rest } = root
  const kickerId = useId()
  const titleId = useId()
  const bodyId = useId()
  const [editing, setEditing] = useState(() => halfWritten(memory) !== undefined)
  useEffect(() => {
    if (!editing) forgetHalfWritten(memory)
  }, [editing, memory])
  const [sent, setSent] = useState(false)
  const [all, setAll] = useState(false)
  /* waiting, it can still be thrown away, which sends nothing; being filed, it can't */
  const waiting = state === IssueDraftState.Waiting
  const filing = state === IssueDraftState.Filing
  const busy = waiting || filing
  const failed = state === IssueDraftState.Failed
  const unsure = state === IssueDraftState.Uncertain
  const open = editing && !busy
  /* saved: the form stays while the save is under way, and closes once it isn't, unless it didn't go through */
  if (sent && !saving) {
    setSent(false)
    if (!refused) setEditing(false)
  }
  const edit = useRefocus<HTMLButtonElement>(open)
  const long = body.length > LONG_CHARS || body.split('\n').length > LONG_LINES

  return (
    <article
      aria-labelledby={open ? kickerId : `${kickerId} ${titleId}`}
      className={cx(s.card, className)}
      data-rhythm={Rhythm.Card}
      {...rest}
    >
      <div className={s.head}>
        <span className={s.kicker} id={kickerId}>
          <BrandMark brand={mark} size={11} className={s.mark} />
          {t.kicker(source, container)}
        </span>
        {!open && (
          <Heading level={headingLevel} id={titleId} className={s.title}>
            {title}
          </Heading>
        )}
      </div>
      {open && onChange ? (
        <EditForm
          title={title}
          body={body}
          labels={labels}
          saving={saving}
          {...(memory === undefined ? {} : { memory })}
          t={t}
          onSave={(next) => {
            onChange(next)
            setSent(true)
          }}
          onCancel={() => setEditing(false)}
        />
      ) : (
        <>
          {body !== '' && (
            <div className={s.bodyWrap}>
              <div id={bodyId} className={cx(s.body, long && !all && s.clamped)}>
                {bodyView ?? <p className={s.plain}>{body}</p>}
              </div>
              {long && (
                <LinkButton className={s.more} aria-expanded={all} aria-controls={bodyId} onClick={() => setAll(!all)}>
                  {all ? t.showLess : t.showAll}
                </LinkButton>
              )}
            </div>
          )}
          {quiet.length > 0 && <p className={s.labels}>{quiet.join(' · ')}</p>}
          {failed && (
            <Problem size="small" className={s.problem}>
              {t.failed(source)}
              {error && <> {error}</>}
            </Problem>
          )}
          <div aria-live="polite">
            {unsure && (
              <p className={s.unsure}>
                {t.uncertain(source)}
                {error && <> {error}</>}
              </p>
            )}
          </div>
          {/* no foot where there is nothing to say or press */}
          {(busy || onAlwaysAtOnce !== undefined || onDiscard !== undefined || onChange !== undefined || onFile !== undefined) && (
            <div className={s.foot}>
              <span className={s.note} aria-live="polite">
                {filing
                  ? t.filing(source)
                  : waiting
                    ? waitingUntil
                      ? t.waitingUntil(source, waitingUntil)
                      : t.waiting(source)
                    : onAlwaysAtOnce &&
                      state === IssueDraftState.Pending && <LinkButton onClick={onAlwaysAtOnce}>{t.alwaysAtOnce}</LinkButton>}
              </span>
              {onDiscard && !filing && (
                <Button variant="quiet" onClick={onDiscard}>
                  {t.discard}
                </Button>
              )}
              {onChange && !busy && (
                <Button ref={edit} onClick={() => setEditing(true)}>
                  {t.edit}
                </Button>
              )}
              {onFile && (
                <Button variant="signal" busy={busy} onClick={onFile}>
                  {failed || unsure ? t.fileAgain : t.file}
                </Button>
              )}
            </div>
          )}
        </>
      )}
    </article>
  )
}

/** The form's words, half written. */
interface HalfEdit {
  readonly title: string
  readonly body: string
  readonly labels: string
}

interface EditFormProps {
  title: string
  body: string
  labels: readonly string[]
  saving: boolean
  memory?: string
  onSave: (edit: IssueDraftEdit) => void
  onCancel: () => void
  t: IssueDraftText
}

/** The draft as a form: its title, its body, and its labels in a line. */
function EditForm({ title: initialTitle, body: initialBody, labels: initialLabels, saving, memory, onSave, onCancel, t }: EditFormProps) {
  const [was] = useState(() => halfWritten<HalfEdit>(memory))
  const [title, setTitle] = useState(was?.title ?? initialTitle)
  const [body, setBody] = useState(was?.body ?? initialBody)
  const [labels, setLabels] = useState(was?.labels ?? initialLabels.join(', '))
  useHalfWritten(memory, { title, body, labels } satisfies HalfEdit)
  const [missing, setMissing] = useState(false)
  const titleField = useRef<HTMLInputElement>(null)
  const titleId = useId()
  const bodyId = useId()
  const labelsId = useId()
  const errorId = useId()
  const hintId = useId()
  // Come back to, it takes no focus from where the person is.
  const focuses = useRef(was === undefined)
  useEffect(() => {
    if (focuses.current) titleField.current?.focus()
  }, [])
  return (
    <form
      aria-label={t.editing}
      className={s.form}
      /* its Escape, not a panel's round it */
      data-own-escape=""
      onSubmit={(e) => {
        e.preventDefault()
        const named = title.trim()
        if (!named) {
          setMissing(true)
          titleField.current?.focus()
          return
        }
        onSave({ title: named, body, labels: parseLabels(labels) })
      }}
      onKeyDown={(e) => {
        if (e.key !== 'Escape') return
        e.preventDefault()
        e.stopPropagation()
        onCancel()
      }}
    >
      <div className={s.fields}>
        <div className={s.row}>
          <label htmlFor={titleId} className={s.label}>
            {t.titleLabel}
          </label>
          <Field
            ref={titleField}
            id={titleId}
            value={title}
            invalid={missing}
            aria-describedby={missing ? errorId : undefined}
            onChange={(e) => {
              setTitle(e.target.value)
              if (e.target.value.trim()) setMissing(false)
            }}
          />
          {missing && <FieldError id={errorId}>{t.titleMissing}</FieldError>}
        </div>
        <div className={s.row}>
          <label htmlFor={bodyId} className={s.label}>
            {t.bodyLabel}
          </label>
          <FieldArea id={bodyId} rows={6} value={body} onChange={(e) => setBody(e.target.value)} />
        </div>
        <div className={s.row}>
          <label htmlFor={labelsId} className={s.label}>
            {t.labelsLabel}
          </label>
          <Field id={labelsId} value={labels} aria-describedby={hintId} onChange={(e) => setLabels(e.target.value)} />
          <span id={hintId} className={s.hint}>
            {t.labelsHint}
          </span>
        </div>
      </div>
      <div className={s.foot}>
        <span className={s.note} />
        <Button variant="quiet" onClick={onCancel}>
          {t.cancel}
        </Button>
        <Button type="submit" busy={saving}>
          {t.save}
        </Button>
      </div>
    </form>
  )
}
