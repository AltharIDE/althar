import { Icon, type IconName } from '@althar/ui/foundations'
import { Heading, type HeadingLevel, HoverCard } from '@althar/ui/primitives'
import { type ReactNode, useId, useState } from 'react'

import s from './parts.module.css'

/*
 * The settings system: the parts every settings page is made of, Althar's own and each project's. Each look draws the
 * same parts its own way (parts.module.css); what a page says and in what order is the page's, the same in every look.
 *
 *   Page      its title, with an ⓘ for what it governs; the sections under it. Never a lede.
 *   Section   a name, an ⓘ for the rest, what is done for all of it at its end. Never a line under its name.
 *   Rows      the settings of a section, together.
 *   Row       one setting: its name (with an ⓘ for more), at most one short line under it, its control at the end.
 *             A row that only matters while another is on sits in under it.
 *   List      things the page keeps, one Item each (repositories, what Run starts, computers): a mark, a name, a fact
 *             in mono, actions on hover; an item opens in place, flat.
 *   Code      commands, flat: never a box.
 *   Figures   how often, as a few numbers in a line.
 *   Note      a line that waits on you.
 *   More      what's rarely needed, folded at the foot of its section.
 *
 * Four sizes of type and no more: the page's title, a section's name, a row's name, and the quiet line under it.
 */

/** What a row or section says beyond its name: on hover or focus of its ⓘ. */
export function Info({ children, label = 'More about this' }: { readonly children: ReactNode; readonly label?: string }) {
  return (
    <HoverCard card={children} placement="above" align="start" width={300}>
      <button type="button" className={s.info} aria-label={label}>
        <Icon name="info" size={13} />
      </button>
    </HoverCard>
  )
}

/** A long note, cut for a row: its first sentence where it's short, the rest under the ⓘ; a long first sentence goes whole under it. */
export const cut = (note: ReactNode, short = 64): { readonly line: ReactNode; readonly tip: ReactNode } => {
  if (typeof note !== 'string') return { line: note, tip: null }
  const found = /^(.+?[.!?])\s+(\S.*)$/su.exec(note)
  const first = found?.[1] ?? note
  const rest = found?.[2] ?? null
  if (first.length > short) return { line: null, tip: note }
  return { line: first.replace(/\.$/u, ''), tip: rest }
}

export interface PageProps {
  readonly title: string
  /** What the page governs, under its title's ⓘ. */
  readonly tip?: ReactNode
  /** What is done for the whole page, at the end of its title. */
  readonly action?: ReactNode
  readonly headingLevel?: HeadingLevel
  readonly side: ReactNode
  readonly banner?: ReactNode
  readonly section: string
  readonly className?: string
  readonly children: ReactNode
}

/** A settings page: the way to each page down the side; beside it, the page open. */
export function Page({ title, tip, action, headingLevel = 1, side, banner, section, className, children }: PageProps) {
  return (
    <div className={[s.page, className].filter(Boolean).join(' ')}>
      {banner}
      <div className={s.columns}>
        <aside className={s.side}>{side}</aside>
        <main className={s.main}>
          <div className={s.sheet} key={section} data-section={section}>
            <header className={s.pageHead}>
              <Heading level={headingLevel} className={s.pageTitle}>
                {title}
              </Heading>
              {tip != null && <Info label={`About ${title}`}>{tip}</Info>}
              {action != null && <div className={s.pageAction}>{action}</div>}
            </header>
            <div className={s.pageBody}>{children}</div>
          </div>
        </main>
      </div>
    </div>
  )
}

export interface SectionProps {
  readonly title: string
  readonly tip?: ReactNode
  readonly action?: ReactNode
  readonly headingLevel?: HeadingLevel
  readonly className?: string
  readonly children?: ReactNode
}

/** A part of a page: its name, and what it holds. */
export function Section({ title, tip, action, headingLevel = 3, className, children }: SectionProps) {
  const id = useId()
  return (
    <section className={[s.section, className].filter(Boolean).join(' ')} aria-labelledby={id}>
      <header className={s.sectionHead}>
        <Heading level={headingLevel} id={id} className={s.sectionTitle}>
          {title}
          {tip != null && <Info label={`About ${title.toLowerCase()}`}>{tip}</Info>}
        </Heading>
        {action != null && <div className={s.sectionAction}>{action}</div>}
      </header>
      <div className={s.sectionBody}>{children}</div>
    </section>
  )
}

/** The settings of a section, together. */
export function Rows({ children, className }: { readonly children: ReactNode; readonly className?: string }) {
  return <div className={[s.rows, className].filter(Boolean).join(' ')}>{children}</div>
}

export interface RowProps {
  readonly name: ReactNode
  readonly tip?: ReactNode
  /** One short line under the name: how it stands, or what it does, never both. */
  readonly line?: ReactNode
  readonly control?: ReactNode
  /** Across the row, under it: what the row opens. */
  readonly under?: ReactNode
  /** Only matters while the row above is on: in under it. */
  readonly indent?: boolean
  /** A picture with its own colours before the name: a product's mark. Never a glyph. */
  readonly mark?: ReactNode
  readonly ids?: { readonly labelledBy: string; readonly describedBy?: string }
  readonly className?: string
}

/** One setting. */
export function Row({ name, tip, line, control, under, indent = false, mark, ids, className }: RowProps) {
  return (
    <div className={[s.row, className].filter(Boolean).join(' ')} data-indent={indent || undefined}>
      <div className={s.rowWords}>
        <span className={s.rowName} id={ids?.labelledBy}>
          {mark != null && (
            <span className={s.rowMark} aria-hidden="true">
              {mark}
            </span>
          )}
          {name}
          {tip != null && <Info>{tip}</Info>}
        </span>
        {line != null && line !== '' && (
          <span className={s.rowLine} id={ids?.describedBy}>
            {line}
          </span>
        )}
      </div>
      {control != null && <div className={s.rowControl}>{control}</div>}
      {under != null && <div className={s.rowUnder}>{under}</div>}
    </div>
  )
}

/** Things the page keeps, one Item each. */
export function List({ children, className }: { readonly children: ReactNode; readonly className?: string }) {
  return (
    <div className={[s.list, className].filter(Boolean).join(' ')} role="list">
      {children}
    </div>
  )
}

export interface ItemProps {
  /** Its picture: an icon of what it is, or a mark with its own colours. */
  readonly icon?: IconName
  readonly mark?: ReactNode
  readonly name: ReactNode
  /** One fact, in mono where it's code: a path, a command. */
  readonly detail?: ReactNode
  readonly mono?: boolean
  /** A quiet fact at its end. */
  readonly aside?: ReactNode
  /** Shown on hover or focus. */
  readonly actions?: ReactNode
  /** Its control, always shown. */
  readonly control?: ReactNode
  /** What it opens in place, flat. */
  readonly open?: ReactNode
  readonly onOpen?: () => void
  readonly opened?: boolean
  /** Just added: it lights up a moment where it landed. */
  readonly fresh?: boolean
}

/** One thing the page keeps. */
export function Item({
  icon,
  mark,
  name,
  detail,
  mono = false,
  aside,
  actions,
  control,
  open,
  onOpen,
  opened = false,
  fresh = false,
}: ItemProps) {
  const head = (
    <>
      {(icon !== undefined || mark != null) && (
        <span className={s.itemPicture} aria-hidden="true" data-mark={mark != null || undefined}>
          {mark ?? <Icon name={icon!} size={15} />}
        </span>
      )}
      <span className={s.itemWords}>
        <span className={s.itemName}>{name}</span>
        {detail != null && <span className={mono ? s.itemCode : s.itemDetail}>{detail}</span>}
      </span>
      {aside != null && <span className={s.itemAside}>{aside}</span>}
      {onOpen !== undefined && <Icon name="chevronD" size={12} className={s.itemChevron} />}
    </>
  )
  return (
    <div
      className={s.item}
      role="listitem"
      data-opened={opened || undefined}
      data-picture={icon !== undefined || mark != null || undefined}
      data-actions={actions != null || undefined}
      data-fresh={fresh || undefined}
    >
      {onOpen !== undefined ? (
        <button type="button" className={s.itemHead} aria-expanded={opened} onClick={onOpen}>
          {head}
        </button>
      ) : (
        <div className={s.itemHead}>{head}</div>
      )}
      {(actions != null || control != null) && (
        <span className={s.itemEnd}>
          {actions != null && <span className={s.itemActions}>{actions}</span>}
          {control}
        </span>
      )}
      {opened && open != null && <div className={s.itemOpen}>{open}</div>}
    </div>
  )
}

/** Commands, flat: each line as it's run; or files, each as it's named (`files`), with no prompt before them. */
export function Code({
  label,
  lines,
  empty,
  files = false,
}: {
  readonly label?: string
  readonly lines: ReadonlyArray<string>
  readonly empty?: string
  readonly files?: boolean
}) {
  return (
    <div className={s.code}>
      {label !== undefined && <span className={s.codeLabel}>{label}</span>}
      {lines.length === 0 ? (
        <span className={s.codeEmpty}>{empty}</span>
      ) : (
        <pre className={s.codeLines} data-files={files || undefined}>
          {lines.map((one, i) => (
            <span key={i}>{one}</span>
          ))}
        </pre>
      )}
    </div>
  )
}

/** How often, as a few numbers in a line. */
export function Figures({
  items,
  foot,
}: {
  readonly items: ReadonlyArray<{ readonly figure: number | string; readonly name: string }>
  readonly foot?: ReactNode
}) {
  return (
    <div className={s.figures}>
      {items.map((one) => (
        <span key={one.name} className={s.figure}>
          <b>{one.figure}</b> {one.name}
        </span>
      ))}
      {foot != null && <span className={s.figuresFoot}>{foot}</span>}
    </div>
  )
}

/** A line that waits on you, or says how something stands. */
export function Note({
  tone = 'plain',
  children,
  action,
}: {
  readonly tone?: 'plain' | 'yours'
  readonly children: ReactNode
  readonly action?: ReactNode
}) {
  return (
    <div className={s.note} data-tone={tone}>
      {tone === 'yours' && <span className={s.noteDot} />}
      <span className={s.noteWords}>{children}</span>
      {action}
    </div>
  )
}

/** What's rarely needed, folded at the foot of its section. */
export function More({ label, children }: { readonly label: string; readonly children: ReactNode }) {
  const [open, setOpen] = useState(false)
  return (
    <div className={s.more} data-open={open || undefined}>
      <button type="button" className={s.moreButton} aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon name="chevron" size={11} className={s.moreChevron} />
        {label}
      </button>
      {open && <div className={s.moreBody}>{children}</div>}
    </div>
  )
}

/** Free content in a section (a picture, a preview), set where its rows would be. */
export function Block({ children, className }: { readonly children: ReactNode; readonly className?: string }) {
  return <div className={[s.block, className].filter(Boolean).join(' ')}>{children}</div>
}

/** A quiet link-like button, for a row's or section's end. */
export function Quiet({
  children,
  onClick,
  icon,
}: {
  readonly children: ReactNode
  readonly onClick: () => void
  readonly icon?: IconName
}) {
  return (
    <button type="button" className={s.quiet} onClick={onClick}>
      {icon !== undefined && <Icon name={icon} size={12} />}
      {children}
    </button>
  )
}
