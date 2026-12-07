import type { ReactNode } from 'react'

import { Icon, type IconName } from '../../foundations/Icon/Icon'
import { cx } from '../../lib/dom/cx'
import { ToolKind, ToolState, unreachable } from '../../foundations/vocabulary'
import { CopyButton, type CopyButtonText } from '../../primitives/CopyButton/CopyButton'
import { Caret, Disclosure, DisclosureTrigger, Fold, type Disclosable } from '../../primitives/Fold/Fold'
import { useControlled } from '../../lib/dom/controlled'
import { Spinner } from '../../primitives/Spinner/Spinner'
import { Rhythm } from '../../lib/dom/rhythm'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import { ExitShown } from '../Terminal/exitShown'
import s from './Tool.module.css'

/*
 * One row per tool call, by kind: read, edit, search, run, fetch, and the
 * rest. ACP's statuses map to: pending and in progress (cobalt, a spinner
 * for its glyph), completed (ink, and nothing more said), failed (a red
 * cross for its glyph, and the exit code in red where there is one). A call
 * that never ran because someone said no, or was stopped with the turn, is
 * neither: it is set back and says so, without red. Waiting on you is a
 * Permission, not a tool call.
 *
 * A command stays a row like the others: it shows once, on one line, and
 * whole once opened, with what it printed under it. Copy is an icon that
 * shows on hover. An edit opened becomes one sheet: the row is its header and
 * the diff its body.
 */

/** The icon a tool call of a kind goes by: its row's, and its line while it is what a turn is doing now (WorkNow). */
export function glyphOf(kind: ToolKind): IconName {
  switch (kind) {
    case ToolKind.Read:
      return 'file'
    case ToolKind.List:
      return 'folder'
    case ToolKind.Search:
      return 'search'
    case ToolKind.Edit:
      return 'edit'
    case ToolKind.Create:
      return 'create'
    case ToolKind.Delete:
      return 'remove'
    case ToolKind.Move:
      return 'move'
    case ToolKind.Run:
      return 'terminal'
    case ToolKind.Think:
      return 'think'
    case ToolKind.Fetch:
      return 'globe'
    case ToolKind.Mcp:
      return 'plug'
    case ToolKind.Agent:
      return 'agents'
    case ToolKind.PullRequest:
      return 'pr'
    case ToolKind.Comment:
      return 'answer'
    case ToolKind.Push:
      return 'up'
    case ToolKind.Skill:
      return 'knowledge'
    case ToolKind.Other:
      return 'tool'
    default:
      return unreachable(kind)
  }
}

export interface ToolText {
  copy: Partial<CopyButtonText>
  /** After a declined call. */
  declined: string
  /** After a cancelled call. */
  cancelled: string
  /** The name of the link on the target. */
  openTarget: (target: string) => string
  exit: (code: number) => string
  /** Where the person allowed it, where that wasn't here: on their phone, say. */
  allowedFrom: (where: string) => string
  /** Where the person denied it, after "Denied". */
  deniedFrom: (where: string) => string
}

export const toolText: ToolText = {
  copy: { copy: 'Copy command' },
  declined: 'Denied',
  cancelled: 'Stopped',
  openTarget: (target) => `Open ${target}`,
  exit: (code) => `exit ${code}`,
  allowedFrom: (where) => `Allowed from ${where}`,
  deniedFrom: (where) => `from ${where}`,
}

export interface ToolProps extends Disclosable {
  kind: ToolKind
  /** What it did: Read, Ran, Edited. */
  verb: string
  /** What it did it to: a path, a command. The row shows one line of it, and a command over several says there is more; opened, a command shows whole. */
  target: string
  /** A trailing note: a count, lines changed. */
  meta?: ReactNode
  /** For a failed call: the exit code, shown in red. */
  exit?: number
  state?: ToolState
  /** For a declined call: who refused it and why, in a few words, after "Denied". Absent where the person refused it. */
  why?: string
  /**
   * Where the person allowed or denied it, where that wasn't here: the device, by its name, or the command line. Said
   * quietly, as it ran or after "Denied", and cut short with the whole of it on hover where the row is narrow.
   */
  answeredFrom?: string
  took?: string
  /** For a command: what Copy puts on the clipboard. */
  copy?: string
  /** Opens as a sheet, its row the header: for a diff. */
  sheet?: boolean
  /** The output. Without it the row does not open. */
  children?: ReactNode
  /** Opens what it acted on, like the file it edited. With it, the target is a link of its own. */
  onOpenTarget?: () => void
  text?: Partial<ToolText>
}

/** A target as the row shows it: its first line, and an ellipsis when there are more. */
export const oneLine = (target: string): string => {
  const [first = '', ...rest] = target.split('\n')
  return rest.some((line) => line.trim() !== '') ? `${first.trimEnd()} …` : first
}

export function Tool({
  kind,
  verb,
  target,
  meta,
  exit,
  state = ToolState.Done,
  why,
  answeredFrom,
  took,
  copy,
  sheet,
  children,
  onOpenTarget,
  text,
  ...disclosure
}: ToolProps) {
  const t = { ...toolText, ...text }
  /* the row's look follows it open, so the state is held here and handed to the Disclosure */
  const [open, setOpen] = useControlled(disclosure.open, disclosure.defaultOpen ?? false, disclosure.onOpenChange)
  const opens = children != null
  const run = kind === ToolKind.Run
  const sheetable = sheet === true
  const glyph =
    state === ToolState.Running ? (
      <Spinner size="small" />
    ) : state === ToolState.Failed ? (
      <Icon name="close" size={12} />
    ) : (
      <Icon name={glyphOf(kind)} size={12} />
    )
  const linked = onOpenTarget != null
  /* a command opened shows whole, wrapping under itself, so it needn't be said again over its output */
  const whole = run && open && opens
  const shown = whole ? target : oneLine(target)
  /* a linked target is its own button, beside the toggle rather than in it; the toggle still says it for its name */
  const head = (
    <>
      <span className={s.glyph}>{glyph}</span>
      <span className={s.verb}>{verb}</span>{' '}
      {linked ? (
        <VisuallyHidden>{shown}</VisuallyHidden>
      ) : (
        <span className={s.target} title={whole ? undefined : target}>
          {shown}
        </span>
      )}
    </>
  )
  const declined = state === ToolState.Declined
  const from = answeredFrom === undefined ? undefined : declined ? t.deniedFrom(answeredFrom) : t.allowedFrom(answeredFrom)
  const note = (
    <span className={cx(s.meta, from !== undefined && s.yields)}>
      {state === ToolState.Failed && exit !== undefined && <span className={s.exit}>{t.exit(exit)}</span>}
      {declined && <span className={s.said}>{t.declined}</span>}
      {declined && why && (
        <span className={s.why} title={why}>
          {why}
        </span>
      )}
      {state === ToolState.Cancelled && <span className={s.said}>{t.cancelled}</span>}
      {meta}
      {from !== undefined && (
        <span className={cx(s.from, declined && s.why)} title={from}>
          {from}
        </span>
      )}
      {took && <span className={s.took}>{took}</span>}
    </span>
  )
  const label = linked ? (
    head
  ) : (
    <>
      {head}
      {note}
    </>
  )
  return (
    <Disclosure
      open={open}
      onOpenChange={setOpen}
      className={cx(s.tool, s[state], open && sheetable && s.sheet, sheetable && s.sheetable)}
      rhythm={open && sheetable ? Rhythm.Sheet : Rhythm.Tool}
      busy={state === ToolState.Running}
    >
      <div className={cx(s.row, linked && s.linked, whole && s.whole)}>
        {opens ? (
          <DisclosureTrigger>
            {/* its hit area stretches over the whole row, so the caret after Copy still opens it */}
            <button type="button" className={s.toggle}>
              {label}
            </button>
          </DisclosureTrigger>
        ) : (
          <div className={s.toggle}>{label}</div>
        )}
        {linked && (
          <>
            <button type="button" className={s.link} onClick={onOpenTarget} aria-label={t.openTarget(shown)}>
              {shown}
            </button>
            {note}
          </>
        )}
        {copy && (
          <span className={s.copy}>
            <CopyButton value={copy} text={t.copy} ghost />
          </span>
        )}
        {opens && <Caret className={s.caret} />}
      </div>
      {opens && (
        <Fold bleed={false}>
          <div className={s.out}>
            <ExitShown.Provider value={state === ToolState.Failed && exit !== undefined}>{children}</ExitShown.Provider>
          </div>
        </Fold>
      )}
    </Disclosure>
  )
}

export interface ToolGroupProps extends Disclosable {
  /** What the run of calls was: Read 6 files. */
  summary: string
  took?: string
  children: ReactNode
}

/** A run of quiet calls, folded into one line that says what the run was. */
export function ToolGroup({ summary, took, children, ...disclosure }: ToolGroupProps) {
  return (
    <Disclosure {...disclosure}>
      <DisclosureTrigger>
        <button type="button" className={s.groupRow}>
          <span className={s.groupSummary}>{summary}</span>
          {took && <span className={cx(s.took, s.push)}>{took}</span>}
          <Caret />
        </button>
      </DisclosureTrigger>
      <Fold>
        <div className={s.groupBody}>{children}</div>
      </Fold>
    </Disclosure>
  )
}
