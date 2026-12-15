import type { ReactNode } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { TaskKind, TaskStatus, unreachable } from '../../foundations/vocabulary'
import { commandGlance } from '../../lib/code/commandGlance'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { LiveDot } from '../../primitives/LiveDot/LiveDot'
import { MergeFeel, type MergeFeelStage } from '../../primitives/MergeFeel/MergeFeel'
import { NextSteps } from '../../primitives/NextStep/NextStep'
import { Problem } from '../../primitives/Problem/Problem'
import { StepTrack, type TrackItem } from '../../primitives/StepTrack/StepTrack'
import { TaskGlyph } from '../../primitives/TaskGlyph/TaskGlyph'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import b from '../Board/Board.module.css'
import { CardTitle } from '../Board/CardTitle'
import s from './BoardCard.module.css'

/*
 * A task on the board, of any kind, with next to nothing to press: the whole
 * card opens the task, where a permission is answered and the lead is told
 * what's next (only its next steps, in the strip at its foot, may be buttons
 * of their own, as NextStep says). Its top says where it stands in a word, in the lane's colour
 * (cobalt while it runs, violet when it needs you), then its kind's word,
 * then how long. Then its title, and, where the word isn't enough, why, or
 * what went wrong, as a problem.
 * Under them, at most, its steps, one card in the card (the pull request,
 * the branch, what it handed back) and one fact. A task an automation's run
 * started says which, quietly, at its foot, as one another task's lead
 * started says that task. Last, what it offers to do, in
 * the same place on every card: a strip its width.
 */

/**
 * A change's mark at the card's foot, in the colour of what it means: violet, ready and waiting on the person; cobalt,
 * its checks running; red, failing; green, merged; grey, not shipped, a draft or closed.
 */
export type ChangeMarkTone = 'signal' | 'live' | 'danger' | 'ok' | 'still'

export interface BoardChangeMark {
  /** The change's name, said to a screen reader and on hover. */
  name: string
  /** Where it stands, in words: Lane heights: checks failing. */
  says: string
  tone: ChangeMarkTone
}

export interface BoardCardText {
  /** A kind's word on the card; a plain task has none. */
  kind: Record<TaskKind, string>
  /** A kind's word for a task in the person's own checkout (ADR-091): with Local after it, or Local alone. */
  local: (kind: string) => string
  /** The automation whose run it is. */
  from: (automation: string) => string
  /** The task whose lead started it (ADR-097). */
  startedBy: (task: string) => string
  /** What comes before the parent's title, where the title opens the parent. */
  startedByLead: string
  /** What its work goes into, where it isn't the default branch (ADR-093), for a screen reader: the card shows an arrow. */
  toward: (branch: string) => string
  /** How many changes it holds, where it holds several (a task is a conversation plus parts). */
  changes: (count: number) => string
  /** The worker its task runs on (ADR-103), for a screen reader: the tag shows its name alone. */
  runsOn: (worker: string) => string
  /** That worker gone offline, after its name. */
  offline: string
  /** An artifact's own chat, said in its kind's place, with the artifact's glyph (ADR-104). */
  artifact: string
}

export const boardCardText: BoardCardText = {
  kind: {
    // A change is the usual kind: unsaid, so the word only shows where a task is something else.
    [TaskKind.Change]: '',
    [TaskKind.Review]: 'Review',
    [TaskKind.Plain]: '',
  },
  local: (kind) => (kind === '' ? 'Local' : `${kind} · Local`),
  from: (automation) => `From ${automation}`,
  startedBy: (task) => `Started by ${task}`,
  startedByLead: 'Started by',
  toward: (branch) => `Toward ${branch}`,
  changes: (count) => `${count} changes`,
  runsOn: (worker) => `Runs on ${worker}`,
  offline: 'Offline',
  artifact: 'Artifact',
}

/** The worker a card's task runs on, where it isn't the home: its name, and whether it is offline now. */
export interface BoardRunsOn {
  name: string
  offline?: boolean
}

export type BoardCardProps = RootProps<
  'article',
  {
    /** Where it stands: running, in cobalt; needing you, in violet; or still (waiting for an agent, paused, stopped). */
    status?: TaskStatus
    /** Where it stands, in a word or two, as the caller says it: Implement, Ready to accept, Permission. */
    word: string
    /** What it makes: a change or a review says so; a plain task says nothing. */
    kind?: TaskKind
    /** It works in the person's own checkout, Local, said with its kind's word (ADR-091). */
    local?: boolean
    /** It is an artifact's own chat (ADR-104): said with the artifact's glyph, in its kind's place. */
    artifact?: boolean
    /** How long, or since when: 9m. */
    at?: string
    /** What its open errands wait on, in a few plain words each, one line apiece: In the merge queue, Merges once checks pass. */
    errands?: readonly string[] | undefined
    title: string
    /** Under the title, where the word isn't enough to say why it needs you. */
    why?: string
    /** `why` on one line, cut at its end where the card is narrow, whole on hover: a permission's. */
    whyOneLine?: boolean
    /**
     * A command it asks to run, said after `why` on the same one line, short: its first command, cut at its end where the
     * card is narrow. The whole of it is in the task.
     */
    command?: string
    /** The command in full, on hover, where `command` is a shortened form of it. */
    commandWhole?: string
    /**
     * What went wrong, where something did (Claude Code is signed out.): said as a problem, in place of `why`, first
     * under the title. What fixes it goes in `next`, as a NextStep that does it (Sign in again).
     */
    problem?: string
    /** Its steps, where it has some worth seeing. */
    track?: readonly TrackItem[]
    /** The card in the card: what this kind makes, at a glance. */
    object?: ReactNode
    /** One fact, at its foot. */
    foot?: ReactNode
    /**
     * What it offers to do without opening it, or where its task leads: one
     * NextStep, or two, the violet one last. Its last row, a strip its width.
     */
    next?: ReactNode
    /**
     * What can be done to it without opening it, in its top corner, over
     * where it stands, shown as the card is hovered or has the focus: a
     * finished task's Done and Keep for later.
     */
    corner?: ReactNode
    /**
     * What else it can do, as a menu's trigger, beside its corner: shown as the corner is, as the card is hovered or has the
     * focus; always where nothing hovers.
     */
    menu?: ReactNode
    /** The automation whose run it is, by its name: said in a small line, with the automation's mark. */
    from?: string
    /** The task whose lead started it, by its title: said in a small line, as `from` is. */
    startedBy?: string
    /** Opens the task whose lead started it: its title in that line is then a link, apart from the card's own press. */
    onOpenStartedBy?: () => void
    /** The branch its work goes into, where it isn't the default (ADR-093): release/0.8.0, quietly, at its foot. */
    toward?: string
    /**
     * How many changes it holds, where it holds several (a task is a conversation plus parts): "3 changes", quietly, at its
     * foot, apart from where it stands, so a count is never read as so many pull requests in that state.
     */
    changes?: number
    /** A mark for each of its several changes, beside the count, in the task's order. */
    marks?: ReadonlyArray<BoardChangeMark>
    /**
     * The worker its task runs on (ADR-103), where it isn't the home: a small tag on the card's top edge, in the gap above
     * it, shown as the card is hovered or has the focus (always where nothing hovers), so a board at rest looks the same
     * wherever its tasks run. Offline, a warm glyph and the word say so. Nothing in the card moves as it shows.
     */
    runsOn?: BoardRunsOn | null
    /** Where its merge stands, where its strip is Merge: pressed, a ring spreads from the whole card, its strip the button. */
    merge?: MergeFeelStage | null
    /** Open beside the board. */
    current?: boolean
    onOpen?: () => void
    text?: Partial<BoardCardText>
  }
>

/** A change's mark's colour, by its tone; grey, the mark's own, for one still. */
const markClass: Record<ChangeMarkTone, string | undefined> = {
  signal: s.markSignal,
  live: s.markLive,
  danger: s.markDanger,
  ok: s.markOk,
  still: undefined,
}

/** A command in a line: its first command, marked where more follows. */
const firstOf = (command: string) => {
  const { lines, summary } = commandGlance(command)
  const [first = ''] = lines
  return (lines.length > 1 || summary !== null) && !first.endsWith('…') ? `${first} …` : first
}

/** The word's glyph: a live dot while it runs, still, as a board is glanced at; none when it needs you (the violet says it), else the still state's own. */
function Glyph({ status }: { status: TaskStatus }) {
  switch (status) {
    case TaskStatus.Running:
      return <LiveDot />
    case TaskStatus.Yours:
      return null
    case TaskStatus.Queued:
    case TaskStatus.Paused:
    case TaskStatus.Stopped:
    case TaskStatus.Done:
      return <TaskGlyph status={status} />
    default:
      return unreachable(status)
  }
}

/**
 * Where a task came from, when another task's lead started it (ADR-097): a quiet line, with that task's title as a link where
 * it opens it. On a card's foot, and under a plan up next, where there is no card yet.
 */
export function StartedBy({
  task,
  onOpen,
  text,
}: {
  task: string
  onOpen?: (() => void) | undefined
  text?: Partial<BoardCardText> | undefined
}) {
  const t = { ...boardCardText, ...text }
  return (
    <p className={s.from} title={t.startedBy(task)}>
      <Icon name="corner" size={11} />
      {onOpen === undefined ? (
        <>
          <span className={s.fromLead}>{t.startedByLead} </span>
          <span className={s.fromTask}>{task}</span>
        </>
      ) : (
        <>
          <span className={s.fromLead}>{t.startedByLead} </span>
          <LinkButton className={s.fromTask} onClick={onOpen}>
            {task}
          </LinkButton>
        </>
      )}
    </p>
  )
}

/**
 * The worker a card's task runs on, in its tag: said whole to a screen reader, its name alone on screen, cut with "…"
 * where the card is narrow and said whole on hover. A press on it opens the task, as one anywhere on the card does; the
 * card's own button is what the keyboard reaches.
 */
function RunsOn({ runsOn, text, onOpen }: { runsOn: BoardRunsOn; text: BoardCardText; onOpen: (() => void) | undefined }) {
  const offline = runsOn.offline === true
  const said = offline ? `${text.runsOn(runsOn.name)}, ${text.offline.toLowerCase()}` : text.runsOn(runsOn.name)
  return (
    // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions -- the card's own button is the keyboard's way in; this only keeps a press on the tag from falling through to nothing
    <p className={cx(s.runsOn, offline && s.runsOnOffline)} title={said} onClick={onOpen}>
      <Icon name={offline ? 'offline' : 'worker'} size={11} />
      <span className={s.runsOnName} aria-hidden="true">
        {runsOn.name}
      </span>
      {offline && (
        <span className={s.runsOnState} aria-hidden="true">
          · {text.offline}
        </span>
      )}
      <VisuallyHidden>{said}</VisuallyHidden>
    </p>
  )
}

export function BoardCard({
  status = TaskStatus.Running,
  word,
  kind,
  local = false,
  artifact = false,
  at,
  title,
  errands,
  why,
  whyOneLine,
  command,
  commandWhole,
  problem,
  track,
  object,
  foot,
  next,
  corner,
  menu,
  from,
  startedBy,
  onOpenStartedBy,
  toward,
  changes,
  marks,
  merge,
  runsOn,
  current,
  onOpen,
  text,
  className,
  ...rest
}: BoardCardProps) {
  const t = { ...boardCardText, ...text }
  const own = kind === undefined ? '' : t.kind[kind]
  const named = local ? t.local(own) : own
  return (
    <article className={cx(b.card, s.card, s[status], className)} aria-current={current || undefined} {...rest}>
      {runsOn !== undefined && runsOn !== null && <RunsOn runsOn={runsOn} text={t} onOpen={onOpen} />}
      {/* One line however narrow the lane: its kind gives way first, then its word; how long stays whole. */}
      <div className={cx(b.top, s.top)}>
        <span className={s.word}>
          <Glyph status={status} />
          <span className={s.cut}>{word}</span>
        </span>
        {artifact ? (
          <span className={cx(s.kind, s.cut, s.artifact)}>
            <Icon name="boards" size={11} />
            <span className={s.cut}>{t.artifact}</span>
          </span>
        ) : (
          named !== '' && <span className={cx(s.kind, s.cut)}>{named}</span>
        )}
        {at !== undefined && at !== '' && <span className={b.at}>{at}</span>}
      </div>
      <CardTitle className={s.title} onOpen={onOpen}>
        {title}
      </CardTitle>
      {problem !== undefined && problem !== '' ? (
        <Problem size="small">
          <span className={s.clamp} title={problem}>
            {problem}
          </span>
        </Problem>
      ) : command !== undefined && command !== '' ? (
        <p className={s.asks} title={commandWhole ?? command}>
          {why} <code>{firstOf(command)}</code>
        </p>
      ) : (
        why !== undefined &&
        why !== '' && (
          <p className={whyOneLine === true ? s.asks : s.why} title={why}>
            {why}
          </p>
        )
      )}
      {errands?.map((line) => (
        <p className={s.errand} key={line} title={line}>
          {line}
        </p>
      ))}
      {track !== undefined && track.length > 0 && <StepTrack steps={track} labels status={status} className={s.track} />}
      {object !== undefined && object !== null && <div className={s.object}>{object}</div>}
      {foot !== undefined && foot !== null && <div className={b.foot}>{foot}</div>}
      {changes !== undefined && changes > 1 && (
        <p className={s.changes}>
          {marks !== undefined && marks.length > 0 && (
            <span className={s.marks} role="list">
              {marks.map((mark, at) => (
                // oxlint-disable-next-line no-array-index-key -- two changes can share a name across repositories
                <span key={`${mark.name}:${at}`} role="listitem" className={cx(s.mark, markClass[mark.tone])} title={mark.says}>
                  <VisuallyHidden>{mark.says}</VisuallyHidden>
                </span>
              ))}
            </span>
          )}
          <span className={s.count}>{t.changes(changes)}</span>
        </p>
      )}
      {toward !== undefined && toward !== '' && (
        <p className={s.toward} title={t.toward(toward)}>
          <span aria-hidden="true">→</span>
          <VisuallyHidden>{t.toward(toward)}</VisuallyHidden>
          <code aria-hidden="true">{toward}</code>
        </p>
      )}
      {from !== undefined && from !== '' && (
        <p className={s.from} title={t.from(from)}>
          <Icon name="automation" size={11} />
          <span className={s.fromTask}>{t.from(from)}</span>
        </p>
      )}
      {startedBy !== undefined && startedBy !== '' && <StartedBy task={startedBy} onOpen={onOpenStartedBy} text={text} />}
      {next !== undefined && next !== null && next !== false && <NextSteps className={b.strip}>{next}</NextSteps>}
      {((corner !== undefined && corner !== null) || (menu !== undefined && menu !== null)) && (
        <div className={s.corner}>
          {corner}
          {menu}
        </div>
      )}
      {merge !== undefined && <MergeFeel stage={merge} ringCard />}
    </article>
  )
}
