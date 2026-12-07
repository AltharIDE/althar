import { type ComponentProps, Fragment, memo, type ReactNode, useCallback, useLayoutEffect, useRef, useState } from 'react'

import { Verdict } from '@althar/ui/foundations'
import { LinkButton, type ModelInfo } from '@althar/ui/primitives'
import {
  AltharLine,
  Checked,
  logLines,
  Gallery,
  type GalleryShot,
  Markdown,
  Relayed,
  ReviewLine,
  Round,
  shotName,
  glyphOf,
  Thinking,
  ThreadDivider,
  WorkedFor,
  WorkStep as StepRow,
  WorkLine,
  WorkNote,
  WorkNow,
  WorkSaid,
  WorkShots,
  VirtualBlocks,
} from '@althar/ui/thread'

import { piecesOf, shotsOf } from '../../../shared/thread/evidence'
import { handedBy } from '../../../shared/items/handed'
import { linkedWords } from '../../../shared/thread/noteLinks'
import { HandedBack } from '../../../shared/thread/HandedBack'
import { useModelNames } from '../../../shared/models/modelNames'
import {
  type Round as RoundModel,
  type RoundBlock,
  type Said,
  type Shown,
  type WorkStep,
  withoutShotList,
} from '../../../shared/thread/rounds'
import type { Block, StepResult } from '../../../shared/thread/thread'
import { RuleReceipt } from '../../../shared/thread/RuleReceipt'
import { SaidIn } from '../../../shared/code/codeHost'
import { artifactsIn, CanvasLines, McpActs, PartView, ThreadBlocks } from '../../../shared/thread/ThreadBlocks'
import { NewestArtifacts, newestArtifacts } from '../../canvases/ArtifactInThread'
import { FailedTurn } from '../../../shared/thread/WayOut'
import { holdsItem, stopOf } from '../../../shared/thread/virtual'
import { PublishedReport, reportText, ReviewReport } from './Reports'
import { HelperWork } from './HelperWork'
import s from './TaskThread.module.css'
import { duration, lineOf, spentWords } from '../../../shared/thread/turnTime'

/** A helper's row in its lead's thread: who and where, opening in place to what it does (HelperWork). */
function HelperRow({
  id,
  step,
}: {
  id: string
  step: { readonly name: string; readonly branch: string; readonly thread?: string | undefined }
}) {
  const [open, setOpen] = useState(false)
  const thread = step.thread
  return (
    <>
      <StepRow
        data-item={id}
        stamp={workStepText.helper}
        title={`${workStepText.helper} · ${step.name}, ${step.branch}`}
        {...(thread === undefined
          ? {}
          : { action: { label: open ? workStepText.hideWork : workStepText.seeWork, onPress: () => setOpen(!open) } })}
      >
        <strong>{step.name}</strong>, {step.branch}
      </StepRow>
      {open && thread !== undefined && <HelperWork threadId={thread} />}
    </>
  )
}

/** A step of the work's row (a task is a conversation plus parts): its stamp, and the whole of it on hover. */
export const workStepText = {
  newChange: 'New change',
  shipped: 'Shipped',
  merged: 'Merged',
  joined: 'Kept together',
  dropped: 'Dropped',
  helper: 'Helper',
  seeWork: 'See its work',
  hideWork: 'Hide its work',
  keepTogether: 'Keep them together',
  dropIt: 'Drop it',
  whole: (name: string, branch: string, toward: string | null) =>
    `New change · ${name}, on ${branch}${toward === null ? '' : `, into ${toward}`}`,
  waits: (name: string) => `, waits for ${name} to merge`,
}
/*
 * A task's thread in rounds (shared/thread/rounds.ts, ADR-042), as the kit draws
 * them: each ask, then its lead's acknowledgement, the line of its work and
 * its result, with what its report showed; what the coordinator passed on,
 * on the person's side; a reviewer in its own voice; what Althar says. What
 * the person said, what came from outside, questions, runs and the rest are
 * drawn as every thread draws them (ThreadBlocks). Before the lead says
 * anything, its round stands under its name, thinking. What started a
 * round, and what a step reported, carry their item's id (`data-item`), so
 * the Graph face can take the person to them.
 *
 * While the lead works, its round reads as a turn does in Codex's app
 * (ADR-099): how long it has worked, a hairline under it; what it said on
 * the way, in its own words; one line for what it is doing now, replaced
 * in place; and what it is writing now, where its handoff will stand. Once
 * it hands over, or its round ends, the work folds under "Worked for",
 * opening to every step, thought and word of it. A review is one line
 * ("Review · GPT-5.2 · 3 findings · 2 fixed, 1 declined"), opening to what
 * it found and said, and to the lead settling it where a later round handed
 * the work over since (rounds.ts): the lead's latest handoff stands open,
 * so reviews never bury it. A review running is a line too, with nothing
 * of its thinking.
 *
 * A round, and what the person said, redraws only when what it shows
 * changed: typing, the lead's words streaming in and the ticking clock
 * redraw the round they are in, not the whole history before it.
 */

type Shared = Omit<ComponentProps<typeof ThreadBlocks>, 'blocks' | 'card' | 'queued'>

export interface TaskThreadProps extends Shared {
  readonly rounds: ReadonlyArray<RoundBlock>
  /** Complete collection at the latest handoff; older rounds retain their own evidence. */
  readonly gallery?: { readonly reportId: string; readonly shots: ReadonlyArray<GalleryShot> }
  /** What each document was last changed by, so one handed back is read again after an edit (documentVersions). */
  readonly versionOf: (whole: string) => string
  /** Opens another task, by its thread: one this task's lead started, from the line that says so. */
  readonly onOpenTask?: (threadId: string) => void
  /**
   * Where this task's lead started another, in place of a line: a chip that stays current as the task moves, so what became
   * of it shows where it was started (ADR-097). Without it, a line with the task's title, which opens it.
   */
  readonly started?: (task: { readonly threadId: string; readonly title: string }) => ReactNode
  /** What became of a review's findings, in words ("2 fixed, 1 declined"), by its report; undefined while none is settled. */
  readonly settledOf?: (review: string) => string | undefined
  /** A review running now, by who and for how long: a line at the thread's end. */
  readonly reviewing?: { readonly model: ModelInfo; readonly took: string } | null
  /** A step of the work's one way on, where it has one: Keep them together on a change its lead split, Drop it on one its git made. */
  readonly stepAction?: (
    step: Extract<RoundBlock, { kind: 'work_step' }>['step'],
  ) => { readonly label: string; readonly onPress: () => void } | undefined
}

/** One step of a round's work, as its header opens to it. */
function StepView({ step, threadId, worktree }: { step: WorkStep; threadId: string; worktree: string | null }) {
  switch (step.kind) {
    case 'message':
      return <WorkSaid source={step.text} />
    case 'aside':
      return <WorkNote>{step.text}</WorkNote>
    case 'tool':
      return (
        <>
          <PartView part={step} threadId={threadId} />
          {/* what it looked at as it worked: small, under the step that read it, never with what it says */}
          <WorkShots shots={handedBy([{ id: step.id, pictures: step.pictures, files: [] }], worktree).pictures} />
        </>
      )
    default:
      return <PartView part={step} threadId={threadId} />
  }
}

/** What a report showed, as pictures to see large, and runs and notes as what it checked. */
const shownBy = (report: { readonly id: string; readonly result: StepResult }) => {
  const pieces = piecesOf(report.id, report.result.evidence)
  const shots = pieces.flatMap((piece): GalleryShot[] =>
    piece.form === 'picture' ? [{ ...piece.shot, id: piece.id, caption: piece.caption }] : [],
  )
  return { shots, pieces, unverified: report.result.unverified ?? [] }
}

/** Whether two things a round is drawn from are the same, value by value. */
const same = (a: unknown, b: unknown): boolean => {
  if (Object.is(a, b)) return true
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false
  if (Array.isArray(a) !== Array.isArray(b)) return false
  const one = a as Record<string, unknown>
  const other = b as Record<string, unknown>
  const keys = Object.keys(one)
  return keys.length === Object.keys(other).length && keys.every((key) => Object.hasOwn(other, key) && same(one[key], other[key]))
}

/** The documents a round hands back, by their whole path. */
const documentsOf = (block: RoundModel) =>
  [block.ack?.handed, block.result?.handed, block.handed].flatMap((handed) => handed?.documents.map((file) => file.whole) ?? [])

/** The names a report's pictures go by: one taken again later is the same view. */
const shotNames = (report: RoundModel['report']) =>
  report === null ? [] : shownBy(report).shots.map((shot) => shotName(shot.caption) ?? shot.id)

interface RoundProps {
  readonly block: RoundModel
  readonly model: ModelInfo
  /** Who signs it in place of the model: the coordinator, in an aside. */
  readonly signed?: { readonly voice: string; readonly mark: ReactNode }
  /** The names of its pictures an earlier round showed already: shown small, as retakes. */
  readonly retakes: ReadonlyArray<string>
  readonly gallery?: ReadonlyArray<GalleryShot>
  /** What each document it hands back was last changed by. */
  readonly versions: Readonly<Record<string, string>>
  readonly threadId: string
  readonly worktree: string | null
  readonly project: string | undefined
  readonly openFile: ((path: string) => void) | undefined
  /** The ways out of the error it ended with, where it is the thread's last: Try again, and the agent to sign in again. */
  readonly out: { readonly again: boolean; readonly compact: boolean; readonly signIn: string | null } | null
  readonly onTryAgain: () => void
  readonly onCompact: () => void
  readonly onSignIn: (agentId: string) => void
}

/** One round: its ask's acknowledgement, the line of its work, and its result, with what its report showed. */
const RoundView = memo(function RoundView({
  block,
  model,
  signed,
  retakes,
  gallery,
  versions,
  threadId,
  worktree,
  project,
  openFile,
  out,
  onTryAgain,
  onCompact,
  onSignIn,
}: RoundProps) {
  const versionOf = (whole: string) => versions[whole] ?? ''
  const opens = openFile === undefined ? {} : { openFile }

  // What it says, then what it shows and hands back, each a part of the round, spaced as the round spaces them: its own pictures large.
  const said = (one: Said, children?: ReactNode) => (
    <Fragment key={one.id}>
      <SaidIn.Provider value={one.id}>
        <Markdown source={one.text} streaming={one.live === true} />
      </SaidIn.Provider>
      <Gallery shots={one.handed.pictures.map((picture) => ({ ...picture, caption: picture.label ?? picture.name }))} />
      {children}
      <HandedBack handed={{ ...one.handed, pictures: [] }} threadId={threadId} versionOf={versionOf} {...opens} />
    </Fragment>
  )

  // Pictures it showed the person, each set where it showed it.
  const pictures = (sets: ReadonlyArray<Shown>) =>
    sets.map((shown) => <Gallery key={shown.id} data-item={shown.id} shots={shotsOf(shown.id, shown.pictures)} />)

  const work = block.work
  // A round that said nothing is its line alone, with who worked.
  if (
    block.ack === null &&
    block.result === null &&
    block.report === null &&
    block.failed === null &&
    block.shown.before.length === 0 &&
    work !== null &&
    !block.live
  )
    return (
      <>
        <WorkLine
          who={model}
          took={work.spent === null ? work.took : duration(work.spent.total)}
          summary={[work.counts, ...(work.spent === null ? [] : [lineOf(work.spent) ?? ''])].filter((words) => words !== '').join(' · ')}
        >
          {work.steps.map((step) => (
            <StepView key={step.id} step={step} threadId={threadId} worktree={worktree} />
          ))}
        </WorkLine>
        <McpActs parts={block.parts} />
        <CanvasLines drawn={block.drawn} />
      </>
    )
  const report = block.report
  const shown = report === null ? null : shownBy(report)
  const before = new Set(retakes)
  const fresh = gallery ?? shown?.shots.filter((shot) => !before.has(shotName(shot.caption) ?? shot.id)) ?? []
  const retaken = gallery === undefined ? (shown?.shots.filter((shot) => !fresh.includes(shot)) ?? []) : []
  const names = new Set(fresh.flatMap((shot) => shotName(shot.caption) ?? []))
  const showing = shown !== null && (
    <>
      <Gallery shots={fresh} retaken={retaken} />
      <Checked pieces={shown.pieces} unverified={shown.unverified} />
    </>
  )
  // What Copy takes: what it said last, else first.
  const copy = block.live ? undefined : (block.result ?? block.ack)?.text
  // Its work: what it said first, then each step, thought and word of it on the way, as its header opens to it.
  const ack = block.ack
  const trail = [
    ...(ack === null
      ? []
      : [
          <Fragment key={ack.id}>
            <WorkSaid source={ack.text} />
            <HandedBack handed={ack.handed} threadId={threadId} versionOf={versionOf} {...opens} />
          </Fragment>,
        ]),
    ...(work?.steps.map((step) => <StepView key={step.id} step={step} threadId={threadId} worktree={worktree} />) ?? []),
  ]
  // At work, what it has said on the way so far, as it said it; what it writes now stands where its answer will, under it.
  const onTheWay = [
    ...(ack === null ? [] : [{ id: ack.id, text: ack.text }]),
    ...(work?.steps.flatMap((step) => (step.kind === 'message' && step.text.trim() !== '' ? [{ id: step.id, text: step.text }] : [])) ??
      []),
  ]
  const doing = work?.doing ?? null
  // What it writes now, and then the same words as its result, stand in one place, so they never draw again as it ends.
  const answer = block.result ?? block.writing
  return (
    <Round
      model={model}
      {...(signed === undefined ? {} : { signed })}
      at={block.at}
      {...(copy === undefined ? {} : { copy })}
      {...(report === null ? {} : { 'data-item': report.id })}
      // Every message it shows, so a search can bring the person to the one it found.
      data-items={[
        ...new Set(
          [
            ...block.parts.flatMap((part) => (part.kind === 'message' ? [part.id] : [])),
            ack?.id,
            block.result?.id,
            block.writing?.id,
            report?.id,
          ].filter((id) => id !== undefined),
        ),
      ].join(' ')}
    >
      {work !== null && (
        <WorkedFor
          took={work.spent === null ? work.took : duration(work.spent.total)}
          {...(work.spent === null ? {} : { spent: spentWords(work.spent) })}
          {...(work.spent === null || lineOf(work.spent) === undefined ? {} : { most: lineOf(work.spent) })}
          live={work.live && !block.answered}
          {...(onTheWay.length === 0
            ? {}
            : {
                said: onTheWay.map((one) => (
                  <SaidIn.Provider key={one.id} value={one.id}>
                    <Markdown source={one.text} />
                  </SaidIn.Provider>
                )),
              })}
          {...(doing === null
            ? {}
            : { now: <WorkNow {...(doing.tool === null ? {} : { icon: glyphOf(doing.tool) })}>{doing.text}</WorkNow> })}
        >
          {trail.length === 0 ? undefined : trail}
        </WorkedFor>
      )}
      <McpActs parts={block.parts} />
      <RuleReceipt parts={block.parts} {...(project === undefined ? {} : { project })} />
      {pictures(block.shown.before)}
      {answer !== null &&
        said(
          block.result === null ? answer : { ...block.result, text: withoutShotList(block.result.text, names) },
          block.result === null ? undefined : showing,
        )}
      {/* what it handed over along the way, with no result yet to stand with */}
      {block.result === null && (
        <>
          <Gallery shots={block.handed.pictures.map((picture) => ({ ...picture, caption: picture.label ?? picture.name }))} />
          <HandedBack handed={{ ...block.handed, pictures: [] }} threadId={threadId} versionOf={versionOf} {...opens} />
        </>
      )}
      {/* its report's words stand for its answer where it gave none, once its turn is over: it may still be writing one */}
      {answer === null && report !== null && !block.live && (
        <>
          <Markdown source={report.result.built ?? report.result.summary} />
          {showing}
        </>
      )}
      {pictures(block.shown.after)}
      <CanvasLines drawn={block.drawn} />
      {block.failed !== null && (
        <FailedTurn
          text={block.failed.text}
          detail={block.failed.detail}
          failure={block.failed.failure}
          {...(out?.again === true ? { onTryAgain } : {})}
          {...(out?.compact === true ? { onCompact } : {})}
          {...(out == null || out.signIn === null ? {} : { onSignIn: () => onSignIn(out.signIn ?? '') })}
        />
      )}
    </Round>
  )
}, same)

/** What the person said, which draws from nothing but itself. */
const YouView = memo(
  function YouView({
    block,
    threadId,
    undoable,
    onUndoFrom,
    onTryAgain,
  }: {
    block: Block
    threadId: string
    undoable: boolean
    onUndoFrom?: ((id: string) => void) | undefined
    /** Sends again what wasn't sent. */
    onTryAgain?: (() => void) | undefined
  }) {
    return (
      <ThreadBlocks
        threadId={threadId}
        blocks={[block]}
        undoable={undoable ? [block.id] : []}
        onUndoFrom={onUndoFrom}
        onTryAgain={onTryAgain}
      />
    )
  },
  (before, after) =>
    before.threadId === after.threadId &&
    before.undoable === after.undoable &&
    before.onUndoFrom === after.onUndoFrom &&
    before.onTryAgain === after.onTryAgain &&
    same(before.block, after.block),
)

/** What the thread says of a task this task's lead started, before its title, which opens it. */
const STARTED = 'Started'

export function TaskThread({
  rounds,
  versionOf,
  onOpenTask,
  started,
  settledOf,
  reviewing = null,
  gallery,
  stepAction,
  ...shared
}: TaskThreadProps) {
  const { threadId, worktree = null, openFile, session, project, onTryAgain, onCompact, onSignIn } = shared
  const named = useModelNames()
  // A round on the model its own turn ran, as the runtime recorded it; an older one without, on the thread's current
  // session, as before.
  const modelOf = (agentId: string | null, model: string | null = null) =>
    agentId !== null && model !== null
      ? named(agentId, model)
      : session != null && agentId === session.agentId
        ? named(agentId, session.model, session.account)
        : named(agentId)
  // Opening a file goes through one function that stays, so a round drawn before opens it as the person now does.
  const opening = useRef(openFile)
  useLayoutEffect(() => {
    opening.current = openFile
  })
  const open = useCallback((path: string) => opening.current?.(path), [])
  // So do a failed round's ways out.
  const acting = useRef({ onTryAgain, onCompact, onSignIn })
  useLayoutEffect(() => {
    acting.current = { onTryAgain, onCompact, onSignIn }
  })
  const tryAgain = useCallback(() => acting.current.onTryAgain?.(), [])
  const compact = useCallback(() => acting.current.onCompact?.(), [])
  const signIn = useCallback((agentId: string) => acting.current.onSignIn?.(agentId), [])
  // The thread's last round, where an error ended it, has its ways out.
  const last = rounds.findLast((block) => block.kind === 'round' || block.kind === 'waiting')
  const outOf = (block: RoundModel) =>
    block !== last || block.failed === null
      ? null
      : {
          again: shared.retryable === true && onTryAgain !== undefined,
          compact: onCompact !== undefined,
          signIn: onSignIn === undefined ? null : (block.agentId ?? session?.agentId ?? null),
        }
  // What the person said that the failed last round took and holds for them: that round's Try again is the one for it, so
  // its own line offers none. Held behind rounds since, its line is the only place to try it again.
  const onFailed = new Set<string>()
  if (last?.kind === 'round' && outOf(last)?.again === true)
    for (let at = rounds.indexOf(last) - 1; at >= 0 && rounds[at]?.kind !== 'round'; at--) {
      const block = rounds[at]
      if (block?.kind === 'you') onFailed.add(block.id)
    }
  // The pictures already shown, by their names: a later report's retakes of a view aren't shown again. Read through
  // every round in order, drawn or not, as only those near the view are drawn.
  const seen = new Set<string>()
  const retakesOf = new Map<string, ReadonlyArray<string>>()
  const note = (block: RoundModel) => {
    const names = shotNames(block.report)
    retakesOf.set(
      block.id,
      names.filter((name) => seen.has(name)),
    )
    for (const name of names) seen.add(name)
  }
  for (const block of rounds) {
    if (block.kind === 'round') note(block)
    else if (block.kind === 'verdict' && block.settle !== null) note(block.settle)
  }

  const round = (block: RoundModel) => {
    const retakes = retakesOf.get(block.id) ?? []
    return (
      <RoundView
        key={block.id}
        block={block}
        model={modelOf(block.agentId, block.model)}
        {...(shared.signed === undefined ? {} : { signed: shared.signed })}
        retakes={retakes}
        {...(block.report?.id === gallery?.reportId ? { gallery: gallery?.shots } : {})}
        versions={Object.fromEntries(documentsOf(block).map((whole) => [whole, versionOf(whole)]))}
        threadId={threadId}
        worktree={worktree}
        project={project}
        openFile={openFile === undefined ? undefined : open}
        out={outOf(block)}
        onTryAgain={tryAgain}
        onCompact={compact}
        onSignIn={signIn}
      />
    )
  }

  const draw = (block: RoundBlock) => {
    switch (block.kind) {
      case 'round':
        return round(block)
      case 'waiting':
        return (
          <Round
            key={block.id}
            model={modelOf(session?.agentId ?? null)}
            {...(shared.signed === undefined ? {} : { signed: shared.signed })}
          >
            <Thinking {...(block.took === null ? {} : { took: block.took })} slow={block.slow}>
              {block.starting}
            </Thinking>
          </Round>
        )
      case 'relayed':
        return <Relayed key={block.id} title={block.title} body={block.body} data-item={block.id} />
      case 'althar':
        if (block.task !== undefined && started !== undefined) return <Fragment key={block.id}>{started(block.task)}</Fragment>
        return (
          <AltharLine
            key={block.id}
            tone={block.tone}
            {...(block.details === undefined ? {} : { details: block.details })}
            {...(block.logs === undefined
              ? {}
              : {
                  logs: block.logs.map((log) => ({
                    name: log.name,
                    url: log.url,
                    lines: log.log === null ? null : logLines(log.log),
                    missing: log.missing,
                  })),
                })}
          >
            {block.task !== undefined && onOpenTask !== undefined ? (
              <>
                {STARTED} <LinkButton onClick={() => onOpenTask(block.task?.threadId ?? '')}>{block.task.title}</LinkButton>
              </>
            ) : (
              linkedWords(block.text, block.links)
            )}
          </AltharLine>
        )
      case 'folder':
        return (
          <ThreadDivider key={block.id} icon="folder">
            {block.text}
          </ThreadDivider>
        )
      case 'work_step': {
        // A step of the work: a change started, its name in ink, its branch as code, and what it works toward where that isn't
        // the task's; shipped or merged, with its pull request; kept together with another, or dropped.
        const { step } = block
        const action = stepAction?.(step)
        // A helper its lead started: its row opens in place to its work (ADR-087).
        if (step.kind === 'helper') return <HelperRow key={block.id} id={block.id} step={step} />
        if (step.kind !== 'new_change')
          return (
            <StepRow
              key={block.id}
              data-item={block.id}
              stamp={workStepText[step.kind]}
              tone={step.kind === 'shipped' || step.kind === 'merged' ? 'done' : 'new'}
              title={`${workStepText[step.kind]} · ${step.name}, ${step.branch}`}
            >
              <strong>{step.name}</strong>
              {step.kind === 'joined' ? ', onto ' : step.kind === 'dropped' ? ', its branch stays: ' : ', '}
              <code>{step.branch}</code>
            </StepRow>
          )
        return (
          <StepRow
            key={block.id}
            data-item={block.id}
            stamp={workStepText.newChange}
            title={`${workStepText.whole(step.name, step.branch, step.toward)}${step.waits === undefined ? '' : workStepText.waits(step.waits)}`}
            {...(action === undefined ? {} : { action })}
          >
            <strong>{step.name}</strong>, on <code>{step.branch}</code>
            {step.toward === null ? null : (
              <>
                , into <code>{step.toward}</code>
              </>
            )}
            {step.waits === undefined ? null : workStepText.waits(step.waits)}
          </StepRow>
        )
      }
      case 'verdict': {
        // One line: who reviewed, what it found, what became of it; opened, its findings and words, and the lead settling them.
        // A review after a merge whose findings the project's rule doesn't bring back: they stay here, and nothing waits.
        const settled = settledOf?.(block.id) ?? (block.result.afterMerge?.kept === true ? reportText.kept : undefined)
        return (
          <ReviewLine
            key={block.id}
            data-item={block.id}
            {...(block.settle?.report == null ? {} : { 'data-items': block.settle.report.id })}
            model={block.model === null ? named(block.result.agentId) : named(block.result.agentId, block.model)}
            verdict={block.result.verdict === 'pass' ? Verdict.Pass : Verdict.Changes}
            findings={block.result.findings.length}
            {...(settled === undefined ? {} : { settled })}
          >
            <ReviewReport id={block.id} result={block.result} said={false} />
            {block.settle !== null && round(block.settle)}
          </ReviewLine>
        )
      }
      case 'published':
        // Althar's own words for it, and the pull request under them, as every thread shows one.
        return (
          <div key={block.id} className={s.published} data-item={block.id}>
            <PublishedReport result={block.result} />
          </div>
        )
      case 'you':
        return (
          <YouView
            key={block.id}
            block={block}
            threadId={threadId}
            undoable={shared.undoable?.includes(block.id) === true}
            onUndoFrom={shared.onUndoFrom}
            onTryAgain={onFailed.has(block.id) ? undefined : onTryAgain}
          />
        )
      default:
        return <ThreadBlocks key={block.id} {...shared} blocks={[block as Block]} />
    }
  }
  // Only the blocks near the view are drawn, however long the thread (VirtualBlocks). Each artifact the lead started shows
  // in its newest item, read through every round, drawn or not.
  const drawn = (
    <NewestArtifacts.Provider value={newestArtifacts(artifactsOfRounds(rounds))}>
      <VirtualBlocks
        count={rounds.length}
        keyOf={(i) => rounds[i]!.id}
        render={(i) => draw(rounds[i]!)}
        holds={(i, itemId) => holdsItem(rounds[i], itemId)}
        stopOf={(i) => stopOf(rounds, i)}
        memory={threadId}
      />
    </NewestArtifacts.Provider>
  )
  return reviewing === null ? (
    drawn
  ) : (
    <>
      {drawn}
      <ReviewLine model={reviewing.model} live took={reviewing.took} />
    </>
  )
}

/** The artifacts a lead's thread shows, in order: started in a round, or arrived later as a block of their own. */
const artifactsOfRounds = (rounds: ReadonlyArray<RoundBlock>) =>
  rounds.flatMap((block) =>
    block.kind === 'round'
      ? block.drawn.flatMap((part) => (part.kind === 'artifact' ? [{ id: part.id, artifact: part.artifact }] : []))
      : artifactsIn([block as Block]),
  )
