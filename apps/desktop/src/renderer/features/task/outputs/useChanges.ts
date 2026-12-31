import { useCallback, useEffect, useRef, useState } from 'react'

import type { ChangedSince, DiffLine as ApiDiffLine, DiffFrom, DiffLook, DiffRanges, TaskFinding } from '@althar/contracts'
import { DiffLineKind } from '@althar/ui/foundations'
import { type FileView, type ViewedFinding, worstFirst } from '@althar/ui/outputs'
import { type DiffLine } from '@althar/ui/thread'

import { messageOf } from '../../../data/client'
import { usePress } from '../../../data/press'
import { useServices } from '../../../data/Services'
import { useImagesFollow } from '../../../shared/code/finds'
import { isGenerated } from '../../../shared/tasks/generated'

/*
 * A task's change, over the whole window: whether it's open, the file you're
 * on, and that file's diff, read from the runtime when you get to it. And
 * what its reviews found, read each time it opens and as the change moves,
 * each where it is in the change now: the finding you're on, and a way to
 * open it on a review's findings.
 *
 * And what it is measured from (decisions: desktop-app § A diff since you
 * looked): the base, the whole change; since the person last looked; or since
 * a round. The look is kept as the diff opens, before anything is read, and
 * the points it offers then are from the look before it; closed, they are read
 * again as the task changes, from the look kept. Opened from Review the diff
 * after a round that answered a review or their comments, it opens on Since
 * you looked, as the points read as it opens say, unless the person picked
 * first. Picking one shows at once and reads its files behind it; Since you
 * looked's came with the points.
 */

/** Whether the diff is measured from its base, since the person looked, or since a round, by the turn it began with. */
export const SINCE_BASE = 'base'
export const SINCE_SEEN = 'seen'
const ROUND = 'round:'
export const roundKey = (turn: string) => `${ROUND}${turn}`

/** The point a choice names, as the runtime reads it; none for the base, or one the points read don't offer. */
export const fromOf = (value: string, ranges: DiffRanges | null): Exclude<DiffFrom, { kind: 'base' }> | undefined => {
  if (value === SINCE_SEEN) return ranges?.seen == null ? undefined : { kind: 'after', turn: ranges.seen.turn }
  if (!value.startsWith(ROUND)) return undefined
  const turn = value.slice(ROUND.length)
  return ranges?.rounds.some((round) => round.turn === turn) === true ? { kind: 'before', turn } : undefined
}

/**
 * What a read since a point is for: the task, the choice, and the point it names as read then, so a read from one
 * look's turn is never shown for another's under the same choice.
 */
const sinceKey = (taskId: string | null, value: string, from: DiffFrom | undefined) =>
  `${taskId ?? ''}:${value}:${from === undefined || from.kind === 'base' ? 'base' : `${from.kind}:${from.turn}`}`

/** What the diff is measured from, the points it offers, and what it holds from there. */
export interface ChangesRange {
  /** `base`, `seen`, or a round's key. */
  readonly value: string
  /** The points offered, as last read; null before they are, or where the runtime has none to offer. */
  readonly ranges: DiffRanges | null
  /** The files changed since the point, and how many more only before; null for the base, or while they are read. */
  readonly since: ChangedSince | null
  /** Why the point last picked couldn't be read: the diff went back to what it was. */
  readonly failed: string | null
  readonly pick: (value: string) => void
}

export interface ChangesModel {
  /** Open, on a file or on the first. */
  readonly open: boolean
  readonly selected: string | null
  readonly view: FileView
  readonly show: (path?: string) => void
  readonly select: (path: string) => void
  readonly retry: () => void
  readonly close: () => void
  /** What the task's reviews found, as the Changes view shows them. */
  readonly findings: ReadonlyArray<ViewedFinding>
  /** The files they name that the change left alone. */
  readonly untouched: ReadonlyArray<string>
  /** The finding you're on. */
  readonly finding: string | null
  readonly goToFinding: (id: string) => void
  /** Opens on a review's findings, by its report: its worst first, or with `index`, that one, in the reviewer's order. */
  readonly showFindings: (review: string, index?: number) => void
  readonly range: ChangesRange
}

const KINDS: Readonly<Record<ApiDiffLine['kind'], DiffLineKind>> = {
  hunk: DiffLineKind.Hunk,
  context: DiffLineKind.Context,
  added: DiffLineKind.Added,
  removed: DiffLineKind.Removed,
}

/** A line as the runtime gives it, as the kit draws it. */
export const lineOf = (line: ApiDiffLine): DiffLine => ({ ...line, kind: KINDS[line.kind] }) as DiffLine

/** A finding as the runtime gives it, as the Changes view shows it. */
export const viewedFinding = (finding: TaskFinding): ViewedFinding => ({
  id: finding.id,
  weight: finding.severity,
  title: finding.title,
  claim: finding.claim,
  state: finding.state,
  reason: finding.reason,
  commit: finding.commit,
  path: finding.at?.path ?? null,
  line: finding.at?.line ?? null,
})

/** Which of a review's findings to open on, the review by its attempt: that one in the reviewer's order, else its worst. */
export const findingFor = (findings: ReadonlyArray<TaskFinding>, review: string | null, index?: number): TaskFinding | undefined => {
  const its = findings.filter((finding) => finding.review === review)
  if (index !== undefined && its[index] !== undefined) return its[index]
  return worstFirst(its.map((finding) => ({ ...finding, weight: finding.severity })))[0]
}

/**
 * `moved` says the change or its reviews moved, so what was found is read
 * and placed again, and the file you're on read again with it: the files'
 * paths and sizes, and the reports, say. A file's diff shows only once
 * what was found is read for the same moment, so no note sits on lines it
 * wasn't placed in.
 */
export const useChanges = (taskId: string | null, first: string | null, moved = ''): ChangesModel => {
  const { client } = useServices()
  const [open, setOpen] = useState(false)
  const [selected, setSelected] = useState<string | null>(null)
  const [attempt, setAttempt] = useState(0)
  /* The last diff read, by the file and attempt it was read for: until the one you're on arrives, it is loading. */
  const [read, setRead] = useState<{ readonly key: string; readonly view: FileView } | null>(null)
  /* What the reviews found, by the task and moment it was read for, and the review asked about; and the finding to open on, once it is read. */
  const [found, setFound] = useState<{
    readonly taskId: string
    readonly moved: string
    readonly review: string | null
    readonly findings: ReadonlyArray<TaskFinding>
  } | null>(null)
  const [finding, setFinding] = useState<string | null>(null)
  // The review opened on, by its report: its run's findings are the ones shown until the view opens another way.
  const [asked, setAsked] = useState<string | undefined>(undefined)
  const [wanted, setWanted] = useState<{ readonly index?: number } | null>(null)
  // What it is measured from, the points it offers as read for this task, and the files since the point picked, by when read.
  const [value, setValue] = useState(SINCE_BASE)
  const [offered, setOffered] = useState<{ readonly taskId: string; readonly moved: string; readonly read: DiffRanges } | null>(null)
  const [since, setSince] = useState<{
    readonly key: string
    readonly moved: string
    readonly read: ChangedSince
  } | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  // The look kept as the diff opened, for the task it was kept for: the look before it, as its keeping answered, that
  // the diff open now is measured from; undefined where it couldn't be kept. And the opening that waits on the points
  // read then to choose what it opens on, until the person picks.
  const [look, setLook] = useState<{ readonly taskId: string; readonly before: DiffLook | null | undefined } | null>(null)
  const looking = useRef<Promise<unknown>>(Promise.resolve())
  const pending = useRef(false)
  const isOpen = useRef(open)
  isOpen.current = open
  const ranges = offered?.taskId === taskId ? offered.read : null
  const held = useRef(ranges)
  held.current = ranges
  const from = fromOf(value, ranges)
  const rangeKey = sinceKey(taskId, value, from)
  // Since you looked came with the points; another point, once read for it.
  const shownSince =
    from === undefined
      ? null
      : since?.key === rangeKey
        ? since
        : value === SINCE_SEEN && ranges?.seen != null && offered !== null
          ? { key: rangeKey, moved: offered.moved, read: { files: ranges.seen.files, earlier: ranges.seen.earlier } }
          : null
  const findings = found?.taskId === taskId ? found.findings : []
  // Since a point, a file changed since: the one you're on where it is one, else the first; none while they are read.
  const onFile = selected ?? first
  const sinceFiles = shownSince?.read.files
  const path =
    from === undefined
      ? onFile
      : sinceFiles === undefined
        ? null
        : sinceFiles.some((file) => file.path === onFile)
          ? onFile
          : ((sinceFiles.find((file) => !isGenerated(file.path)) ?? sinceFiles[0])?.path ?? null)
  // A file the change left alone that a finding names is read whole, every line unchanged.
  const untouched = [...new Set(findings.flatMap((one) => (one.at?.untouched === true ? [one.at.path] : [])))]
  const whole = from === undefined && path !== null && untouched.includes(path)
  const key = `${path ?? ''}:${whole}:${attempt}:${moved}:${rangeKey}`

  // The look, kept as the diff opens: whether it is still open when it lands or not, it is the moment it opened.
  useEffect(() => {
    if (!open || taskId === null) return
    let current = true
    const sent = client.seeTaskDiff({ taskId })
    looking.current = sent.catch(() => undefined)
    sent.then(
      (before) => {
        if (current) setLook({ taskId, before })
      },
      // A home that can't keep it measures the next look from the one it kept, as it does this one.
      () => {
        if (current) setLook({ taskId, before: undefined })
      },
    )
    return () => {
      current = false
    }
  }, [client, open, taskId])

  // The points offered: read as the task opens and again as it changes, from the look kept; open, once its look is
  // kept, from the look its keeping answered, whoever else opens the diff meanwhile. A home without them offers the
  // base alone.
  const ready = !open || look?.taskId === taskId
  const looked = open && look?.taskId === taskId ? look.before : undefined
  useEffect(() => {
    if (taskId === null || !ready) return
    let current = true
    looking.current
      .then(() => client.getDiffRanges({ taskId, ...(looked === undefined ? {} : { looked }) }))
      .then(
        (read) => {
          if (!current) return
          setOffered({ taskId, moved, read })
          // Opened from Review the diff and nothing picked since: on what changed since the look where a round since
          // answered a review or comments, as read now rather than as the task last had it.
          if (open && pending.current) {
            pending.current = false
            setValue(read.answered && read.seen !== null ? SINCE_SEEN : SINCE_BASE)
          }
        },
        () => undefined,
      )
    return () => {
      current = false
    }
  }, [client, open, taskId, ready, looked, moved])

  // What changed since the point picked, read again as the change moves while it is open.
  const stale = shownSince !== null && shownSince.moved !== moved
  useEffect(() => {
    if (!open || taskId === null || from === undefined || !stale) return
    let current = true
    client.getChangedFiles({ taskId, from }).then(
      (read) => {
        if (current) setSince({ key: rangeKey, moved, read })
      },
      // Read again with the next move; what was read stays meanwhile.
      () => undefined,
    )
    return () => {
      current = false
    }
  }, [client, open, taskId, from, stale, rangeKey, moved])

  const press = usePress({ latest: true })
  const pick = useCallback(
    (next: string) => {
      if (taskId === null) return
      pending.current = false
      const was = value
      const point = fromOf(next, held.current)
      void press({
        show: () => {
          setFailed(null)
          setValue(point === undefined ? SINCE_BASE : next)
        },
        send: () =>
          point === undefined || (next === SINCE_SEEN && held.current?.seen != null)
            ? Promise.resolve(null)
            : client.getChangedFiles({ taskId, from: point }),
        kept: (read) => {
          if (read !== null) setSince({ key: sinceKey(taskId, next, point), moved, read })
        },
        back: (failure) => {
          setValue(was)
          setFailed(messageOf(failure))
        },
      })
    },
    [client, press, taskId, value, moved],
  )

  useEffect(() => {
    if (!open || taskId === null) return
    let current = true
    client.getTaskFindings({ taskId, ...(asked === undefined ? {} : { review: asked }) }).then(
      (answer) => {
        if (current) setFound({ taskId, moved, review: answer.review, findings: answer.findings })
      },
      // Without them, the change shows as it would without a review.
      () => {
        if (current) setFound({ taskId, moved, review: null, findings: [] })
      },
    )
    return () => {
      current = false
    }
  }, [client, open, taskId, moved, asked])

  // Opened on a review: once what it found is read, its finding, in its file.
  if (wanted !== null && found !== null && found.taskId === taskId) {
    const target = findingFor(found.findings, found.review, wanted.index)
    setWanted(null)
    if (target !== undefined) {
      setFinding(target.id)
      if (target.at !== null) setSelected(target.at.path)
    }
  }

  // While it waits for the review's findings, the file it would open on isn't read the wrong way.
  const waiting = wanted !== null
  useEffect(() => {
    if (!open || waiting || taskId === null || path === null) return
    let current = true
    const diff = whole
      ? client.getFileDiff({ taskId, path, untouched: true })
      : from === undefined
        ? client.getFileDiff({ taskId, path })
        : client.getFileDiff({ taskId, path, from })
    diff.then(
      (read) => {
        if (current)
          setRead({
            key,
            view: {
              state: 'ready',
              lines: read.lines.map(lineOf),
              truncated: read.truncated,
              ...(read.whole === true ? { whole: true } : {}),
            },
          })
      },
      (error: unknown) => {
        if (current) setRead({ key, view: { state: 'failed', message: messageOf(error) } })
      },
    )
    return () => {
      current = false
    }
    // `from` is in the key, by the point it names.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [client, open, waiting, taskId, path, whole, key])

  useImagesFollow(read ?? undefined)
  return {
    open,
    selected: path,
    view: read?.key === key && (found === null || found.moved === moved) ? read.view : { state: 'loading' },
    show: useCallback((at?: string) => {
      if (at !== undefined) setSelected(at)
      setAsked(undefined)
      // Review the diff after a round that answered a review or their comments: since they looked, the whole change a
      // press away. A file asked for opens on the whole change, where it is.
      // Until the points read as it opens say otherwise: as the task last had them.
      const read = held.current
      pending.current = at === undefined && !isOpen.current
      setValue(at === undefined && read?.answered === true && read.seen !== null ? SINCE_SEEN : SINCE_BASE)
      setFailed(null)
      setOpen(true)
    }, []),
    select: setSelected,
    retry: useCallback(() => setAttempt((count) => count + 1), []),
    close: useCallback(() => {
      pending.current = false
      setOpen(false)
      setLook(null)
      setValue(SINCE_BASE)
    }, []),
    findings: findings.map(viewedFinding),
    untouched,
    finding,
    goToFinding: setFinding,
    showFindings: useCallback((review: string, index?: number) => {
      // Read afresh, so it opens on where the finding is now.
      setFound(null)
      setAsked(review)
      setWanted(index === undefined ? {} : { index })
      // Each finding's note opens at its line in the whole change.
      pending.current = false
      setValue(SINCE_BASE)
      setOpen(true)
    }, []),
    range: { value: from === undefined ? SINCE_BASE : value, ranges, since: shownSince?.read ?? null, failed, pick },
  }
}
