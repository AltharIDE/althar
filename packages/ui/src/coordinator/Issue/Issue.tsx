import { type ReactNode, useState } from 'react'

import type { Brand } from '../../foundations/brands/brands'
import { Icon } from '../../foundations/Icon/Icon'
import { BrandMark } from '../../foundations/Marks/Marks'
import type { IssuePriority, IssueStatus } from '../../foundations/vocabulary'
import { cx } from '../../lib/dom/cx'
import { safeHref } from '../../lib/dom/safeHref'
import { Button } from '../../primitives/Button/Button'
import { Segmented } from '../../primitives/Segmented/Segmented'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import { PriorityGlyph, StatusGlyph } from './Glyphs'
import s from './Issue.module.css'
import { Pixels } from './Pixels'

/*
 * An issue, unfurled where its link was pasted. It reads as coming from
 * outside: the tracker's mark and name above the title, its own status and
 * priority below. Linear's card is the one place Linear's colour is used.
 */

export interface IssueText {
  /** For the link, after the title: where it opens. */
  opensIn: (source: string) => string
  unread: string
  connect: (source: string) => string
}

export const issueText: IssueText = {
  opensIn: (source) => `, opens in ${source} in a new tab`,
  unread: 'Couldn’t read this issue',
  connect: (source) => `Connect ${source}`,
}

interface IssueBase {
  /** The tracker's mark. */
  mark: Brand
  /** The tracker's name: Linear. */
  source: string
  /** The issue's key: MER-231. */
  id: string
  /** linear: Linear's colours and a field of squares. plain: ink, for any other tracker. */
  tone?: 'linear' | 'plain'
  text?: Partial<IssueText>
}

export interface IssueProps extends IssueBase {
  title: string
  /** The issue in the tracker; a link only when it is http or https. */
  href: string
  /** Its workflow state, in the tracker's words. */
  status?: { state: IssueStatus; label: string }
  priority?: { level: IssuePriority; label: string }
  /** Anything else in a line: due date, team. */
  meta?: string
}

export function Issue({ mark, source, id, tone = 'plain', title, href, status, priority, meta, text }: IssueProps) {
  const t = { ...issueText, ...text }
  /* the field of squares moves only while you point at the card or focus it */
  const [live, setLive] = useState(false)
  const on = () => setLive(true)
  const off = () => setLive(false)
  const link = safeHref(href)
  const body = (
    <>
      {tone === 'linear' && <Pixels className={s.pixels} playing={live} />}
      <span className={s.logo}>
        <BrandMark brand={mark} size={16} />
      </span>
      <span className={s.main}>
        <span className={s.top}>
          <b>{source}</b>
          <span className={s.id}>{id}</span>
        </span>
        <span className={s.title}>
          {title}
          {link && <VisuallyHidden>{t.opensIn(source)}</VisuallyHidden>}
        </span>
        {(status || priority || meta) && (
          <span className={s.meta}>
            {status && (
              <span className={s.glyphed}>
                <StatusGlyph status={status.state} />
                {status.label}
              </span>
            )}
            {priority && (
              <span className={s.glyphed}>
                <PriorityGlyph priority={priority.level} />
                {priority.label}
              </span>
            )}
            {meta && <span>{meta}</span>}
          </span>
        )}
      </span>
      {link && <Icon name="external" size={12} className={s.go} />}
    </>
  )
  if (!link) return <span className={cx(s.issue, s[tone], s.still)}>{body}</span>
  return (
    <a
      className={cx(s.issue, s[tone])}
      href={link}
      target="_blank"
      rel="noreferrer"
      onPointerEnter={on}
      onPointerLeave={off}
      onFocus={on}
      onBlur={off}
    >
      {body}
    </a>
  )
}

export interface IssueUnreadProps extends IssueBase {
  /** Why it could not be read. */
  reason: string
  /** Connect the tracker. Without it, no button. */
  onConnect?: () => void
}

/** A link to an issue the tracker would not let us read: what went wrong, and how to fix it. */
export function IssueUnread({ mark, source, id, reason, onConnect, text }: IssueUnreadProps) {
  const t = { ...issueText, ...text }
  return (
    <span className={cx(s.issue, s.unread)}>
      <span className={s.logo}>
        <BrandMark brand={mark} size={16} />
      </span>
      <span className={s.main}>
        <span className={s.top}>
          <b>{source}</b>
          <span className={s.id}>{id}</span>
        </span>
        <span className={s.title}>{t.unread}</span>
        <span className={s.meta}>
          <span>{reason}</span>
        </span>
      </span>
      {onConnect && (
        <Button className={s.fix} onClick={onConnect}>
          {t.connect(source)}
        </Button>
      )}
    </span>
  )
}

export interface IssueRefProps {
  mark?: Brand
  id: string
  /** Draw the mark in Linear's colour. */
  linear?: boolean
  /** The other issues it came from, after this one, each on its own tracker. */
  also?: ReadonlyArray<Omit<IssueRefProps, 'also'>>
}

/** Where a task came from, inline: the tracker's mark and the issue's key; for several, each. */
export function IssueRef({ mark, id, linear, also = [] }: IssueRefProps) {
  const one = (ref: Omit<IssueRefProps, 'also'>) => (
    <span key={ref.id} className={s.from}>
      {ref.mark && <BrandMark brand={ref.mark} size={11} className={ref.linear ? s.fromLinear : undefined} />}
      <span className={s.fromId}>{ref.id}</span>
    </span>
  )
  const first = one({ id, ...(mark === undefined ? {} : { mark }), ...(linear === undefined ? {} : { linear }) })
  if (also.length === 0) return first
  return (
    <span className={s.froms}>
      {first}
      {also.map(one)}
    </span>
  )
}

export interface IssuePartText {
  /** The choice's name, for the issue's key: What merging does to MER-231. */
  label: (id: string) => string
  /** The task does all of it: its merge closes the issue. */
  closes: string
  /** The task does part of it: its merge says what landed and leaves the issue open. */
  part: string
}

export const issuePartText: IssuePartText = {
  label: (id) => `What merging does to ${id}`,
  closes: 'Closes it',
  part: 'Part of it',
}

export interface IssuePartProps {
  /** The issue's key: MER-231. */
  id: string
  /** The task does only part of the issue. */
  partOf: boolean
  onChange: (partOf: boolean) => void
  /** The issue's card, drawn in the same frame above the choice. */
  children: ReactNode
  text?: Partial<IssuePartText>
}

/**
 * A task's issue with its foot: whether the task does all of it, so its merge
 * closes it, or only part, so its merge says what landed and leaves it open.
 */
export function IssuePart({ id, partOf, onChange, children, text }: IssuePartProps) {
  const t = { ...issuePartText, ...text }
  return (
    <div className={s.tray}>
      {children}
      <div className={s.foot}>
        <Segmented
          label={t.label(id)}
          options={[
            { value: 'closes', label: t.closes },
            { value: 'part', label: t.part },
          ]}
          value={partOf ? 'part' : 'closes'}
          onChange={(value) => onChange(value === 'part')}
        />
      </div>
    </div>
  )
}
