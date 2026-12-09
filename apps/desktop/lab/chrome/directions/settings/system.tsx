import { Icon, type IconName } from '@althar/ui/foundations'
import { Field, HoverCard, IconButton } from '@althar/ui/primitives'
import { type ComponentType, type ReactNode, isValidElement, useId, useState } from 'react'

import { usePick } from '../../state.ts'
import s from './system.module.css'

/*
 * 8 · The settings system: a few parts every settings page is made of, so each page reads the same way and teaches
 * as it goes.
 *
 *   Page       its title, and a lede: what the page governs, in a line. (SettingsLayout's own lede.)
 *   Summary    the page read back in a sentence, as it stands now: what the settings add up to.
 *   Section    a part of a page: its name, a line on it, an ⓘ for the rest, what is done for all of it at its end.
 *   Row        one setting: its name and one line under it on the left, its control at the end. Never more than a
 *              line: the rest of what it says waits under the ⓘ beside its name, shown on hover or focus.
 *   Sentence   a setting said as a sentence, its picks in it (what works today: the Finished sentence). Its name
 *              where a row's is, the sentence where a row's line is: one anatomy, two sizes.
 *   Table      one row per repository, its columns the settings each has: never a row per repository per setting.
 *   Well       code, flat on the page: no card inside the sheet.
 *   Tokens     a long list (commands, sites): grouped, counted, folded after a few, found by typing.
 *   Tally      what happened, as figures and bars, not prose.
 *   More       what is rarely needed, a click away at the foot of its section.
 *
 * Rules the parts keep: nothing on the sheet has a border of its own; a row has no glyph (pictures are marks: a
 * product's, a project's); every row's control lines up at the end; a section is apart by space and one hairline.
 */

/** Whether the system is picked: the kit's settings parts become its parts. */
export const useSystem = () => usePick('settings') !== 'today'

/**
 * B · Grouped: the same parts, with a hierarchy and fewer words. The page sits on the canvas, not a sheet; a section is
 * a heading over a panel of its rows, and the only hairlines are between rows inside a panel. No page or section
 * lede, no summary: a row says one short line at most, the rest under an ⓘ that shows as the row is pointed at.
 */
export const useGrouped = () => usePick('settings') === 'b'

/** In B, a row's line is short: one longer goes under its ⓘ. */
const SHORT = 64

/** A note, split for a row: its first sentence shown, the rest under the ⓘ. */
export const splitNote = (note: ReactNode): { readonly line: ReactNode; readonly rest: string | null } => {
  if (typeof note !== 'string') return { line: note, rest: null }
  const found = /^(.+?[.!?])\s+(\S.*)$/su.exec(note)
  if (found === null) return { line: note, rest: null }
  return { line: found[1], rest: found[2] ?? null }
}

/** More on a setting, on hover or focus: its ⓘ. */
export function Info({ children, label = 'More about this' }: { readonly children: ReactNode; readonly label?: string }) {
  return (
    <HoverCard card={children} placement="above" align="start" width={300}>
      <button type="button" className={s.info} aria-label={label}>
        <Icon name="info" size={13} />
      </button>
    </HoverCard>
  )
}

/** The page read back in a sentence, as it stands. */
export function Summary({ children }: { readonly children: ReactNode }) {
  if (useGrouped()) return null
  return <p className={s.summary}>{children}</p>
}

/** A part of a page. */
export function Section({
  title,
  lede,
  tip,
  action,
  icon,
  children,
}: {
  readonly title: string
  readonly lede?: ReactNode
  readonly tip?: ReactNode
  readonly action?: ReactNode
  readonly icon?: IconName
  readonly children?: ReactNode
}) {
  const id = useId()
  const grouped = useGrouped()
  return (
    <section className={s.section} aria-labelledby={id}>
      <header className={s.sectionHead}>
        <div className={s.sectionWords}>
          <h3 id={id} className={s.sectionTitle}>
            {icon !== undefined && <Icon name={icon} size={14} className={s.sectionIcon} />}
            {title}
            {tip != null && <Info label={`More about ${title.toLowerCase()}`}>{tip}</Info>}
          </h3>
          {lede != null && !grouped && <p className={s.lede}>{lede}</p>}
        </div>
        {action != null && <div className={s.sectionAction}>{action}</div>}
      </header>
      {children}
    </section>
  )
}

/** Rows of settings, ruled between. */
export function Rows({ children }: { readonly children: ReactNode }) {
  return <div className={s.rows}>{children}</div>
}

/** One setting: its name, a line, its ⓘ, its control at the end. */
export function Row({
  label,
  line: givenLine,
  tip: givenTip,
  control,
  under,
  mark,
  indent = false,
  ids,
}: {
  readonly label: ReactNode
  readonly line?: ReactNode
  readonly tip?: ReactNode
  readonly control?: ReactNode
  readonly under?: ReactNode
  /** A picture with its own colours: a product's mark. Never a glyph. */
  readonly mark?: ReactNode
  readonly indent?: boolean
  readonly ids?: { readonly labelledBy: string; readonly describedBy?: string }
}) {
  const grouped = useGrouped()
  let line = givenLine
  let tip = givenTip
  if (grouped && typeof line === 'string' && line.length > SHORT) {
    tip = tip == null ? line : `${line} ${typeof tip === 'string' ? tip : ''}`
    line = undefined
  }
  return (
    <div className={s.row} data-indent={indent || undefined}>
      <div className={s.words}>
        <span className={s.label} id={ids?.labelledBy}>
          {mark != null && (
            <span className={s.mark} aria-hidden="true">
              {mark}
            </span>
          )}
          {label}
          {tip != null && <Info>{tip}</Info>}
        </span>
        {line != null && (
          <span className={s.line} id={ids?.describedBy}>
            {line}
          </span>
        )}
      </div>
      {control != null && <div className={s.control}>{control}</div>}
      {under != null && <div className={s.under}>{under}</div>}
    </div>
  )
}

/** A setting said as a sentence, its picks in it: its name where a row's is, the sentence under it. */
export function Sentence({ label, tip, children }: { readonly label: string; readonly tip?: ReactNode; readonly children: ReactNode }) {
  return (
    <div className={s.row} data-sentence="">
      <div className={s.words}>
        <span className={s.label}>
          {label}
          {tip != null && <Info>{tip}</Info>}
        </span>
        <p className={s.sentence}>{children}</p>
      </div>
    </div>
  )
}

/** What is rarely needed, a click away at the foot of its section. */
export function More({ label, names, children }: { readonly label: string; readonly names?: string; readonly children: ReactNode }) {
  const [open, setOpen] = useState(false)
  return (
    <div className={s.more} data-open={open || undefined}>
      <button type="button" className={s.moreButton} aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon name="chevron" size={11} className={s.moreChevron} />
        <span>{label}</span>
        {!open && names !== undefined && <span className={s.moreNames}>{names}</span>}
      </button>
      {open && <div className={s.moreBody}>{children}</div>}
    </div>
  )
}

/** One row per repository, its columns the settings each has. */
export function Table({
  columns,
  align = [],
  rows,
  foot,
}: {
  readonly columns: ReadonlyArray<string>
  /** Each column after the repository's: its words at the start, or a control at the end (the default). */
  readonly align?: ReadonlyArray<'start' | 'end'>
  readonly rows: ReadonlyArray<{
    readonly id: string
    readonly name: string
    readonly where?: string
    readonly cells: ReadonlyArray<ReactNode>
    /** What opens under it, where it opens. */
    readonly open?: ReactNode
  }>
  readonly foot?: ReactNode
}) {
  return (
    <div className={s.table} style={{ '--cols': columns.length - 1 } as never} role="table">
      <div className={s.tr} data-head="" role="row">
        {columns.map((one, i) => (
          <span key={one} className={s.th} role="columnheader" data-align={i === 0 ? 'start' : (align[i - 1] ?? 'end')}>
            {one}
          </span>
        ))}
      </div>
      {rows.map((row) => (
        <div key={row.id} className={s.group}>
          <div className={s.tr} role="row">
            <span className={s.repo} role="cell">
              <Icon name="folder" size={14} className={s.repoIcon} />
              <span className={s.repoName}>{row.name}</span>
              {row.where !== undefined && <span className={s.repoWhere}>{row.where}</span>}
            </span>
            {row.cells.map((cell, i) => (
              <span key={i} className={s.td} role="cell" data-align={align[i] ?? 'end'}>
                {cell}
              </span>
            ))}
          </div>
          {row.open != null && <div className={s.open}>{row.open}</div>}
        </div>
      ))}
      {foot != null && <p className={s.tableFoot}>{foot}</p>}
    </div>
  )
}

/** Code, flat on the page. */
export function Well({ label, lines, empty }: { readonly label?: string; readonly lines: ReadonlyArray<string>; readonly empty?: string }) {
  return (
    <div className={s.well}>
      {label !== undefined && <span className={s.wellLabel}>{label}</span>}
      {lines.length === 0 ? (
        <span className={s.wellEmpty}>{empty}</span>
      ) : (
        <pre className={s.wellCode}>
          {lines.map((one, i) => (
            <span key={i}>
              <i>{i + 1}</i>
              {one}
            </span>
          ))}
        </pre>
      )}
    </div>
  )
}

/** A long list, grouped, counted and folded: the first few, then how many more; open, found by typing. */
export function Tokens({
  groups,
  fold = 3,
  noun,
  onRemove,
  onAdd,
  addLabel,
}: {
  readonly groups: ReadonlyArray<{ readonly name: string; readonly items: ReadonlyArray<string> }>
  /** How many of each group show while it is folded. */
  readonly fold?: number
  readonly noun: string
  readonly onRemove?: (item: string) => void
  /** What is typed, added; a problem with it, said back. */
  readonly onAdd?: (typed: string) => string | undefined
  readonly addLabel?: string
}) {
  const grouped = useGrouped()
  const folded = grouped ? 0 : fold
  const [open, setOpen] = useState(false)
  const [find, setFind] = useState('')
  const [adding, setAdding] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const total = groups.reduce((n, g) => n + g.items.length, 0)
  const needle = find.trim().toLowerCase()
  const shown = groups
    .map((g) => ({ ...g, items: needle === '' ? g.items : g.items.filter((one) => one.toLowerCase().includes(needle)) }))
    .filter((g) => g.items.length > 0)
  return (
    <div className={s.tokens} data-open={open || undefined}>
      {open && (
        <div className={s.tokenFind}>
          <Icon name="search" size={13} className={s.tokenFindIcon} />
          <input
            className={s.tokenField}
            placeholder={`Find among ${total} ${noun}`}
            value={find}
            onChange={(event) => setFind(event.target.value)}
            aria-label={`Find ${noun}`}
          />
        </div>
      )}
      <div className={s.tokenGroups}>
        {shown.map((group) => {
          const items = open ? group.items : group.items.slice(0, folded)
          const left = group.items.length - items.length
          return (
            <div key={group.name} className={s.tokenGroup}>
              <span className={s.tokenGroupName}>
                {group.name} <span className={s.tokenCount}>{group.items.length}</span>
              </span>
              <span className={s.tokenList}>
                {items.map((item) => (
                  <span key={item} className={s.token} title={item}>
                    <code>{item}</code>
                    {open && onRemove !== undefined && (
                      <button type="button" className={s.tokenRemove} aria-label={`Remove ${item}`} onClick={() => onRemove(item)}>
                        <Icon name="close" size={9} />
                      </button>
                    )}
                  </span>
                ))}
                {left > 0 && (
                  <button type="button" className={s.tokenMore} onClick={() => setOpen(true)}>
                    +{left}
                  </button>
                )}
              </span>
            </div>
          )
        })}
      </div>
      <div className={s.tokenFoot}>
        <button type="button" className={s.textButton} onClick={() => setOpen(!open)}>
          {open ? 'Fold' : `All ${total} ${noun}`}
        </button>
        {onAdd !== undefined &&
          (adding === null ? (
            <button type="button" className={s.textButton} onClick={() => setAdding('')}>
              <Icon name="plus" size={11} /> {addLabel ?? 'Add'}
            </button>
          ) : (
            <form
              className={s.tokenAdd}
              onSubmit={(event) => {
                event.preventDefault()
                const said = onAdd(adding)
                if (said === undefined) {
                  setAdding(null)
                  setProblem(null)
                } else setProblem(said)
              }}
            >
              <Field
                autoFocus
                value={adding}
                onChange={(event) => setAdding(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Escape') setAdding(null)
                }}
                aria-label={addLabel ?? 'Add'}
                className={s.tokenAddField}
              />
              {problem !== null && <span className={s.problem}>{problem}</span>}
            </form>
          ))}
      </div>
    </div>
  )
}

/** What happened, as figures: asked and allowed, refused and worked around, each a bar on one scale. */
export function Tally({
  rows,
  none,
}: {
  readonly rows: ReadonlyArray<{
    readonly name: string
    readonly asked: number
    readonly allowed: number
    readonly refused: number
    readonly around: number
  }>
  readonly none: string
}) {
  const grouped = useGrouped()
  if (rows.length === 0) return <p className={s.lede}>{none}</p>
  if (grouped) return <TallyGrouped rows={rows} />
  const most = Math.max(...rows.map((one) => Math.max(one.asked, one.refused)), 1)
  const bar = (n: number, of: number, tone: 'ask' | 'refuse') => (
    <span className={s.bar} data-tone={tone}>
      <span className={s.barWhole} style={{ width: `${(n / most) * 100}%` }}>
        <span className={s.barPart} style={{ width: n === 0 ? 0 : `${(of / n) * 100}%` }} />
      </span>
    </span>
  )
  return (
    <div className={s.tally} role="table">
      <div className={s.tallyRow} data-head="" role="row">
        <span role="columnheader">What</span>
        <span role="columnheader">Asked you · allowed</span>
        <span role="columnheader">Refused · found another way</span>
      </div>
      {rows.map((one) => (
        <div key={one.name} className={s.tallyRow} role="row">
          <span className={s.tallyName} role="cell">
            {one.name}
          </span>
          <span className={s.tallyCell} role="cell">
            {one.asked === 0 ? (
              <span className={s.zero}>—</span>
            ) : (
              <>
                <span className={s.figure}>
                  {one.asked} <span className={s.of}>· {one.allowed}</span>
                </span>
                {bar(one.asked, one.allowed, 'ask')}
              </>
            )}
          </span>
          <span className={s.tallyCell} role="cell">
            {one.refused === 0 ? (
              <span className={s.zero}>—</span>
            ) : (
              <>
                <span className={s.figure}>
                  {one.refused} <span className={s.of}>· {one.around}</span>
                </span>
                {bar(one.refused, one.around, 'refuse')}
              </>
            )}
          </span>
        </div>
      ))}
    </div>
  )
}

/** B's tally: three figures, and the one thing behind most of them in a line. */
function TallyGrouped({
  rows,
}: {
  readonly rows: ReadonlyArray<{
    readonly name: string
    readonly asked: number
    readonly allowed: number
    readonly refused: number
    readonly around: number
  }>
}) {
  const sum = (key: 'asked' | 'refused' | 'around') => rows.reduce((n, one) => n + one[key], 0)
  const top = [...rows].sort((a, b) => b.refused - a.refused)[0]
  return (
    <div className={s.stats}>
      <div className={s.stat}>
        <span className={s.statFigure}>{sum('asked')}</span>
        <span className={s.statName}>times it asked you</span>
      </div>
      <div className={s.stat}>
        <span className={s.statFigure}>{sum('refused')}</span>
        <span className={s.statName}>refused</span>
      </div>
      <div className={s.stat}>
        <span className={s.statFigure}>{sum('around')}</span>
        <span className={s.statName}>found another way</span>
      </div>
      {top !== undefined && top.refused > 0 && (
        <p className={s.statFoot}>
          Most refused: <b>{top.name.toLowerCase()}</b>, {top.refused} times.
        </p>
      )}
    </div>
  )
}

/** A line that waits on the person, or says how something stands. */
export function Notice({ tone = 'plain', children }: { readonly tone?: 'plain' | 'yours'; readonly children: ReactNode }) {
  return (
    <p className={s.notice} data-tone={tone}>
      {tone === 'yours' && <span className={s.noticeDot} />}
      {children}
    </p>
  )
}

/** Icon buttons that show on a row's hover. */
export function RowActions({ children }: { readonly children: ReactNode }) {
  return <span className={s.rowActions}>{children}</span>
}
export { IconButton }

/* ---- the kit's own parts, as the system draws them ----------------------------------------------------------------- */

interface GroupProps {
  readonly title: string
  readonly note?: ReactNode
  readonly action?: ReactNode
  readonly children: ReactNode
}

/** The kit's SettingGroup, as a Section: its note's first sentence its lede, the rest under its ⓘ. */
export function LabSettingGroup({ props, Today }: { readonly props: GroupProps; readonly Today: ComponentType<Record<string, unknown>> }) {
  const system = useSystem()
  if (!system) return <Today {...(props as unknown as Record<string, unknown>)} />
  const { line, rest } = splitNote(props.note)
  return (
    <Section title={props.title} lede={line} tip={rest} action={props.action}>
      {props.children}
    </Section>
  )
}

interface RowProps {
  readonly title: string
  readonly note?: ReactNode
  readonly glyph?: ReactNode
  readonly mark?: ReactNode
  readonly indent?: boolean | undefined
  readonly children: (ids: { labelledBy: string; describedBy?: string }) => ReactNode
  readonly under?: ReactNode
}

/** The kit's SettingRow, as a Row: no glyph, one line, the rest under its ⓘ. */
export function LabSettingRow({ props, Today }: { readonly props: RowProps; readonly Today: ComponentType<Record<string, unknown>> }) {
  const system = useSystem()
  const id = useId()
  if (!system) return <Today {...(props as unknown as Record<string, unknown>)} />
  const { line, rest } = splitNote(props.note)
  const ids = { labelledBy: `${id}-t`, ...(props.note === undefined ? {} : { describedBy: `${id}-n` }) }
  return (
    <Row
      label={props.title}
      line={line}
      tip={rest}
      mark={isValidElement(props.mark) ? props.mark : undefined}
      control={props.children(ids)}
      under={props.under}
      indent={props.indent === true}
      ids={ids}
    />
  )
}

/** The system's parts, by name. */
export const system = { Info, Summary, Section, Rows, Row, Sentence, More, Table, Well, Tokens, Tally, Notice, RowActions }
