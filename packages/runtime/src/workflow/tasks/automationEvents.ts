import { type EventSchedule, subjectOf } from '@althar/contracts'
import { type ChangeQuery, type CodeHost, ConnectorFailed, type ListedChange, products, type Repository } from '@althar/connectors'
import type { ProjectId } from '@althar/domain'
import { Effect, Option, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../connections/connections'
import { failureWords } from '../../connections/codeHosts/pullRequestList'
import { type IssueSearch, Issues } from '../../connections/issues/issues'
import { labelled, ofChange, passes, passing as passingOf, PatternTooSlow, reads } from './automationFilters'

/*
 * What happened for an automation that runs on an event (docs/plans/automations.md, "Events"): each look reads the
 * project's repositories on their code hosts, or its trackers, as they are now, and says each thing the event is so of
 * as a sighting, keyed by what it happened to and, where it can happen again to the same one, its version: a pull
 * request at its head, a branch's head, a comment. The automation keeps what it has seen (automation_seen) and runs on
 * what it hasn't; a condition that stops holding, where the look read everything, is let go, so it runs again once it
 * holds again. What the automation narrows its event to (automationFilters.ts) is part of what the event is so of: a
 * pull request retitled so its filters hold is one it comes to be so of. Nothing here starts anything.
 *
 * What Althar's own tasks opened is theirs to watch: a pull request one of them opened is no one else's to run on
 * while it is open. One it opened that merges or closes is, as anyone's is, but for one the automation's own runs
 * opened: it never runs on what it did, its pull requests merging or closing, the default branch moving as one of them
 * merges, or an issue its agent filed, or it would start itself again without end.
 */

/** Pages of an open listing a look reads at most; a listing of merged or closed ones reads its newest page alone. */
const PAGES = 3

/**
 * Pages its first look reads at most, a hundred each, of open pull requests as of issues: read to the end, so what was so
 * before it was turned on isn't taken for new. Every look reads as many issues where no search finds the ones it is after:
 * whose label contains or matches something.
 */
const FIRST_PAGES = 10

/** Pull requests whose checks a look reads where their listing doesn't say how they stand. */
const READ_CHECKS = 20

/** Pull requests updated since their comments were last read whose comments a look reads, the newest first. */
const READ_COMMENTS = 10

/** The newest pull requests of an automation's own whose merge may be what moved the default branch. */
const OWN_MERGES = 5

/** Issues a look reads, but its first, which reads them to the end. */
const ISSUES = 50

/** Something that happened, as a look sights it. */
export interface Sighting {
  /** What it happened to and, where it can happen to it again, its version: what the automation keeps as seen. */
  readonly key: string
  readonly url: string
  /** What it happened to, in a few words, as its run's history names it: `#12 Fix the login`, `DEV-3 Broken export`. */
  readonly title: string
  /** How a review names it: its number, where the project's one repository is where it is; else its link. */
  readonly named: string
  /** A pull request's head as its listing gave it. */
  readonly head: string | null
  /** When it happened, as near as the look can tell: the oldest runs first. */
  readonly at: string
  /** What happened, in a sentence, for its run's brief: the words of others in it are quoted, never instructions. */
  readonly said: string
  /** It happened to a pull request, which a review can take. */
  readonly pullRequest: boolean
  /** The automation's own run did it: seen, and never run on. */
  readonly own?: boolean
  /**
   * When it can have come to be so at the latest, where that is known: one so by the time the automation was turned on was so
   * already, though its first look didn't read as far.
   */
  readonly by?: string
}

/** A pull request whose comments a look read, and what it found there: read, once all of it was seen or run on. */
export interface ReadThrough {
  readonly on: string
  readonly found: ReadonlyArray<string>
}

/**
 * What a look sighted, or why it couldn't look. `whole`, where every place it read was read to its end, so what it
 * didn't sight isn't so; `passing`, where every failure was the network's or the host's limit, which pass by themselves.
 */
export type Sighted =
  | { readonly failed: string; readonly passing: boolean }
  | {
      readonly sightings: ReadonlyArray<Sighting>
      readonly whole: boolean
      readonly failed: ReadonlyArray<string>
      readonly passing: boolean
      readonly read: ReadonlyArray<ReadThrough>
    }

/**
 * What a look goes by: when the automation was turned on, when each pull request's comments were last read with all found
 * there seen or run on (`ReadThrough.on`, in milliseconds), and how many a listing gives at once.
 * `first`, where what it sights is only kept as so already: what it can't read to be sure of is taken as so too.
 */
export interface LookAt {
  readonly automationId: string
  readonly since: string
  readonly read?: ReadonlyMap<string, number>
  readonly listed: number
  readonly first?: boolean
  /** The keys it has seen: what it wouldn't run on costs no call to learn more of. */
  readonly seen?: ReadonlySet<string>
}

/** What an automation's own runs did where its looks read. */
interface Own {
  /** The pull requests they opened, the newest first. */
  readonly changes: ReadonlyArray<{ readonly url: string; readonly number: number | null }>
  /** The issues they filed, by the key a look gives one, with the labels and the assignees they filed each with. */
  readonly issues: ReadonlyMap<string, { readonly labels: ReadonlyArray<string>; readonly assigned: boolean }>
}

const Numbered = Schema.fromJsonString(Schema.Struct({ number: Schema.Number }))
const Strings = Schema.fromJsonString(Schema.Array(Schema.String))
const FiledWith = Schema.fromJsonString(
  Schema.Struct({ assignee: Schema.optional(Schema.NullOr(Schema.Struct({ add: Schema.Array(Schema.Unknown) }))) }),
)

const ownOf = (automationId: string): Effect.Effect<Own, unknown, SqlClient.SqlClient> =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const links = yield* sql<{ url: string; snapshot: string }>`
      SELECT url, snapshot FROM external_links
      WHERE kind = 'change' AND task_id IN (SELECT task_id FROM automation_occurrences WHERE automation_id = ${automationId})
      ORDER BY created_at DESC, rowid DESC`
    const changes = links.map((one) => ({
      url: one.url.toLowerCase(),
      number: Option.getOrNull(Schema.decodeUnknownOption(Numbered)(one.snapshot))?.number ?? null,
    }))
    const filed = yield* sql<{ product: string; ref: string; labels: string; fields: string }>`
      SELECT product, issue_ref AS ref, labels, fields FROM issue_drafts
      WHERE state = 'filed' AND thread_id IN (
        SELECT t.id FROM threads t JOIN automation_occurrences o ON o.task_id = t.task_id WHERE o.automation_id = ${automationId})`
    const issues = filed.map((one) => {
      const labels = Option.getOrElse(Schema.decodeUnknownOption(Strings)(one.labels), () => [])
      const fields = Option.getOrUndefined(Schema.decodeUnknownOption(FiledWith)(one.fields))
      return [`${one.product}:${one.ref}`, { labels, assigned: (fields?.assignee?.add.length ?? 0) > 0 }] as const
    })
    return { changes, issues: new Map(issues) }
  })

interface Found {
  readonly sightings: ReadonlyArray<Omit<Sighting, 'named'> & { readonly number?: number }>
  readonly whole: boolean
  readonly read?: ReadonlyArray<ReadThrough>
}

/** A time as its milliseconds: hosts and trackers write theirs each their own way, with an offset or none, with milliseconds or none. */
const timeOf = (iso: string) => Date.parse(iso)

/** A commit as a line says it: its first twelve characters. */
const short = (sha: string) => sha.slice(0, 12)

/** A listing read on from its last, a few pages at most, newest first; whether it was read to its end. */
const listed = (host: CodeHost, repository: Repository, query: Omit<ChangeQuery, 'limit'>, limit: number, pages: number) =>
  Effect.gen(function* () {
    const read = new Map<string, ListedChange>()
    let until: string | undefined
    for (let page = 0; page < pages; page += 1) {
      const list = yield* host.listChanges(repository, { ...query, limit, ...(until === undefined ? {} : { updatedUntil: until }) })
      const before = read.size
      for (const one of list.changes) read.set(one.id, one)
      if (!list.more) return { changes: [...read.values()], whole: true }
      // A host that can't read on lists from the newest again: nothing new, nothing more to read.
      if (read.size === before) break
      until = list.changes.at(-1)?.updatedAt
    }
    return { changes: [...read.values()], whole: false }
  })

/** What happened to a repository's pull requests, as the event asks: each that it is so of. */
const pullRequestsOf = (
  place: { readonly connectionId: string; readonly host: CodeHost },
  repository: Repository,
  me: string,
  ours: ReadonlySet<string>,
  own: Own,
  schedule: EventSchedule,
  at: LookAt,
): Effect.Effect<Found, ConnectorFailed | PatternTooSlow> =>
  Effect.gen(function* () {
    const every = schedule.every
    const ended = every === 'pullRequestMerged' || every === 'pullRequestClosed'
    const ready = every === 'pullRequestOpened' || every === 'reviewRequested'
    const query: Omit<ChangeQuery, 'limit'> = {
      state: every === 'pullRequestMerged' ? 'merged' : every === 'pullRequestClosed' ? 'closed' : 'open',
      ...(ready ? { draft: false } : {}),
      ...(every === 'reviewRequested' ? { reviewRequested: true } : {}),
    }
    const list = yield* listed(place.host, repository, query, at.listed, ended ? 1 : at.first === true ? FIRST_PAGES : PAGES)
    const prefix = place.host.words.prefix
    const titleOf = (one: ListedChange) => `${prefix}${one.number} ${one.title}`
    const sighting = (one: ListedChange, version: string | null, said: string, when = one.updatedAt) => ({
      key: `${place.connectionId}:${one.id}${version === null ? '' : `@${version}`}`,
      url: one.url,
      title: titleOf(one),
      number: one.number,
      head: one.headSha,
      at: when,
      said,
      pullRequest: true,
      // Its checks, its conflicts and, on some hosts, its reviews come without its being updated.
      ...(ended ? { by: one.endedAt ?? one.updatedAt } : ready || every === 'pullRequestPushed' ? { by: one.updatedAt } : {}),
    })
    // An open one Althar's own task opened is that task's to watch; one that ended is no news to the automation that opened it.
    const left = ended ? new Set(own.changes.map((one) => one.url)) : ours
    const others = list.changes.filter((one) => !left.has(one.url.toLowerCase()))
    const theirs = yield* passingOf(schedule, others, ofChange)
    const quoted = (one: ListedChange) => `${prefix}${one.number} (titled “${one.title}”)`
    switch (every) {
      case 'pullRequestOpened':
        return {
          sightings: theirs
            .filter((one) => one.author !== null && one.author.login.toLowerCase() !== me)
            .map((one) => sighting(one, null, `Pull request ${quoted(one)} was opened by ${one.author?.login ?? 'someone'}.`)),
          whole: list.whole,
        }
      case 'reviewRequested':
        return {
          sightings: theirs.map((one) => sighting(one, null, `Pull request ${quoted(one)} asks for the person’s review.`)),
          whole: list.whole,
        }
      case 'pullRequestPushed':
        return {
          sightings: theirs.flatMap((one) =>
            one.headSha === null
              ? []
              : [sighting(one, one.headSha, `Pull request ${quoted(one)} got new commits: its head is ${short(one.headSha)}.`)],
          ),
          whole: list.whole,
        }
      case 'checksFailed': {
        // Where the listing doesn't say how its checks stand, its head's checks are read, for so many at most.
        let read = 0
        let whole = list.whole
        const failing: Array<ListedChange> = []
        // Narrowed by which checks fail, those that fail are read for their names, which no listing says.
        const byName = reads(schedule, 'check')
        for (const one of theirs) {
          if (one.headSha === null) continue
          if (one.checks !== null && !(byName && one.checks === 'failed')) {
            if (one.checks === 'failed') failing.push(one)
            continue
          }
          if (read >= READ_CHECKS) {
            whole = false
            // Failing before it was turned on, whichever check did: read by a later look, it isn't new.
            if (at.first === true && one.checks === 'failed') failing.push(one)
            continue
          }
          read += 1
          const failed = (yield* place.host.checks(repository, one.headSha)).filter((check) => check.state === 'failed')
          if (failed.length > 0 && (yield* passes(schedule, { check: failed.map((check) => check.name) }))) failing.push(one)
        }
        return {
          sightings: failing.map((one) =>
            sighting(one, one.headSha, `Checks failed on pull request ${quoted(one)}, at its head ${short(one.headSha ?? '')}.`),
          ),
          whole,
        }
      }
      case 'pullRequestConflicted':
        return {
          sightings: theirs
            .filter((one) => one.conflicts === true)
            .map((one) => sighting(one, one.headSha, `Pull request ${quoted(one)} conflicts with ${one.target}.`)),
          // A listing that doesn't say whether one conflicts can't say it no longer does.
          whole: list.whole && theirs.every((one) => one.conflicts !== undefined),
        }
      case 'pullRequestApproved':
        return {
          sightings: theirs
            .filter((one) => one.reviewDecision === 'approved')
            .map((one) => sighting(one, null, `Pull request ${quoted(one)} was approved.`)),
          whole: list.whole,
        }
      case 'changesRequested':
        return {
          sightings: theirs
            .filter((one) => one.reviewDecision === 'changes_requested')
            .map((one) => sighting(one, null, `A reviewer asked for changes on pull request ${quoted(one)}.`)),
          whole: list.whole,
        }
      case 'pullRequestMerged':
        return {
          sightings: theirs.map((one) => sighting(one, null, `Pull request ${quoted(one)} merged into ${one.target}.`)),
          whole: false,
        }
      case 'pullRequestClosed':
        return {
          sightings: theirs.map((one) => sighting(one, null, `Pull request ${quoted(one)} was closed without merging.`)),
          whole: false,
        }
      case 'pullRequestCommented':
      case 'mentioned': {
        // Only those updated since they were last read can have new comments: the newest few of them, the others at the next look.
        const on = (one: ListedChange) => `${place.connectionId}:${one.id}`
        const due = theirs.filter((one) => timeOf(one.updatedAt) >= (at.read?.get(on(one)) ?? timeOf(at.since)))
        const sightings = []
        const read = []
        for (const one of due.slice(0, READ_COMMENTS)) {
          const found: Array<string> = []
          read.push({ on: on(one), found })
          const activity = yield* place.host.activity(repository, one.number, null)
          for (const comment of activity.comments) {
            if (timeOf(comment.at) <= timeOf(at.since) || comment.author.bot || comment.author.login.toLowerCase() === me) continue
            if (every === 'mentioned' && !place.host.hosting.mentions(comment.body, me)) continue
            if (!(yield* passes(schedule, { comment: [comment.body], commenter: [comment.author.login] }))) continue
            sightings.push({
              ...sighting(
                one,
                null,
                `${comment.author.login} ${every === 'mentioned' ? 'mentioned the person' : 'commented'} on pull request ${quoted(one)}${comment.url === null ? '' : ` (${comment.url})`}.`,
                comment.at,
              ),
              key: `${on(one)}:${comment.id}`,
              by: comment.at,
            })
            found.push(`${on(one)}:${comment.id}`)
          }
        }
        return { sightings, whole: false, read }
      }
      default:
        return { sightings: [], whole: true }
    }
  })

/** Whether a commit is there as one of the automation's own pull requests merged: as its host says now, before Althar heard it did. */
const landedAs = (host: CodeHost, repository: Repository, own: Own, sha: string) =>
  Effect.gen(function* () {
    const here = `${repository.webUrl.toLowerCase()}/`
    const newest = own.changes.filter((one) => one.url.startsWith(here)).slice(0, OWN_MERGES)
    for (const { number } of newest) {
      if (number === null) continue
      const change = yield* host.change(repository, number)
      if (change.state === 'merged' && (change.mergeCommit === sha || change.headSha === sha)) return true
    }
    return false
  })

/** What happened to a repository's default branch: its head, where it moved or its checks failed there. */
const branchOf = (
  place: { readonly connectionId: string; readonly host: CodeHost; readonly path: ReadonlyArray<string> },
  repository: Repository,
  own: Own,
  schedule: EventSchedule,
  at: LookAt,
): Effect.Effect<Found, ConnectorFailed | PatternTooSlow> =>
  Effect.gen(function* () {
    const branch = repository.defaultBranch
    const sha = yield* place.host.branchHead(repository, branch)
    const where = `${branch} of ${place.path.join('/')}`
    const sighting = (said: string) => ({
      key: `${place.connectionId}:${place.path.join('/')}@${sha}`,
      url: '',
      title: `${branch} at ${sha.slice(0, 7)}`,
      head: sha,
      at: new Date(0).toISOString(),
      said,
      pullRequest: false,
    })
    if (schedule.every === 'branchPushed') {
      const pushed = sighting(`${where} got new commits: its head is ${short(sha)}.`)
      if (at.first === true || at.seen?.has(pushed.key) === true) return { sightings: [pushed], whole: true }
      return { sightings: [{ ...pushed, own: yield* landedAs(place.host, repository, own, sha) }], whole: true }
    }
    const failed = (yield* place.host.checks(repository, sha)).filter((check) => check.state === 'failed')
    const passed = failed.length > 0 && (yield* passes(schedule, { check: failed.map((check) => check.name) }))
    return {
      sightings: !passed ? [] : [sighting(`Checks failed on ${where}, at ${short(sha)}: ${failed.map((check) => check.name).join(', ')}.`)],
      whole: true,
    }
  })

/** What happened on the project's repositories, for a pull request's or a branch's event. */
const onHosts = (projectId: ProjectId, schedule: EventSchedule, at: LookAt) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const connections = yield* Connections
    const bindings = yield* sql<{ name: string; remotes: string }>`
      SELECT display_name AS name, remote_fingerprints AS remotes FROM repository_bindings
      WHERE project_id = ${projectId} AND detached_at IS NULL ORDER BY created_at, rowid`
    const links = yield* sql<{ url: string }>`
      SELECT lower(url) AS url FROM external_links WHERE project_id = ${projectId} AND kind = 'change'`
    const ours = new Set(links.map((link) => link.url))
    const own = yield* ownOf(at.automationId)
    const found: Array<Found['sightings'][number]> = []
    const through: Array<ReadThrough> = []
    const failed: Array<string> = []
    let passing = true
    let whole = true
    let reached = 0
    for (const binding of bindings) {
      const remotes = Option.getOrElse(
        Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Array(Schema.String)))(binding.remotes),
        () => [],
      )
      const place = yield* connections.hostOf(remotes)
      if (place === null) continue
      reached += 1
      const read = yield* Effect.gen(function* () {
        const me = (yield* connections.adapters(place.connectionId)).info.account.login.toLowerCase()
        const repository = yield* place.host.repository(place.path)
        return subjectOf(schedule.every) === 'branch'
          ? yield* branchOf(place, repository, own, schedule, at)
          : yield* pullRequestsOf(place, repository, me, ours, own, schedule, at)
      }).pipe(
        Effect.catch((error) => {
          if (!(error instanceof ConnectorFailed) || (error.reason !== 'unreachable' && error.reason !== 'rate_limited')) passing = false
          return Effect.succeed(
            error instanceof ConnectorFailed
              ? failureWords(error, place.host.words.noun)
              : error instanceof PatternTooSlow
                ? error.message
                : `${binding.name} couldn't be read.`,
          )
        }),
      )
      if (typeof read === 'string') {
        failed.push(read)
        whole = false
        continue
      }
      found.push(...read.sightings)
      through.push(...(read.read ?? []))
      if (!read.whole) whole = false
    }
    if (reached === 0) return { failed: 'None of the project’s repositories is on a connected code host.', passing: false }
    if (found.length === 0 && failed.length > 0) return { failed: failed.join(' '), passing }
    return {
      sightings: found.map(({ number, ...one }) => ({ ...one, named: reached === 1 && number !== undefined ? `#${number}` : one.url })),
      whole,
      failed,
      passing,
      read: through,
    }
  })

/** What happened on the project's trackers, for an issue's event. */
const onTrackers = (projectId: ProjectId, schedule: EventSchedule, at: LookAt) =>
  Effect.gen(function* () {
    const issues = yield* Issues
    // Only the label itself is one a tracker finds issues by: one that contains it, or matches it, is read of each issue.
    const exact = schedule.every === 'issueLabeled' && (schedule.match ?? 'is') === 'is'
    const search: IssueSearch =
      schedule.every === 'issueOpened'
        ? { state: 'open', updatedSince: at.since, limit: ISSUES }
        : schedule.every === 'issueAssigned'
          ? { state: 'open', mine: true, limit: ISSUES }
          : { state: 'open', labels: exact ? [schedule.label.trim()] : [], limit: ISSUES }
    // Opened ones are known by when they were made, so its first look needs no more of them than any.
    const few = exact || schedule.every !== 'issueLabeled'
    const found = yield* few && (at.first !== true || schedule.every === 'issueOpened')
      ? issues.find(projectId, search)
      : Effect.gen(function* () {
          let read = yield* issues.find(projectId, { ...search, limit: 100 })
          for (let page = 1; page < FIRST_PAGES && read.next !== null; page += 1) {
            const more = yield* issues.find(projectId, { ...search, limit: 100, cursor: read.next })
            read = { issues: [...read.issues, ...more.issues], failed: [...read.failed, ...more.failed], next: more.next }
          }
          return read
        })
    if (found.issues.length === 0 && found.failed.length > 0) return { failed: found.failed.join(' '), passing: false }
    const said = (issue: (typeof found.issues)[number]) => {
      const named = `${issue.key} (titled “${issue.title}”) on ${products[issue.product].name}`
      if (schedule.every === 'issueOpened') return `Issue ${named} was opened.`
      if (schedule.every === 'issueAssigned') return `Issue ${named} was assigned to the person.`
      return `Issue ${named} is labelled “${exact ? schedule.label.trim() : issue.labels.join('”, “')}”.`
    }
    const wanted =
      schedule.every === 'issueLabeled' && !exact
        ? yield* Effect.filter(found.issues, (issue) => labelled(schedule, issue.labels))
        : found.issues
    const theirs = yield* passingOf(schedule, wanted, (issue) => ({ title: [issue.title], label: issue.labels }))
    // One its own agent filed is no news as it opens, or for a label or someone it was filed with.
    const own = (yield* ownOf(at.automationId)).issues
    const echoes = (issue: (typeof theirs)[number]) => {
      const filed = own.get(`${issue.product}:${issue.ref}`)
      if (filed === undefined || schedule.every === 'issueOpened') return Effect.succeed(filed !== undefined)
      return schedule.every === 'issueLabeled' ? labelled(schedule, filed.labels) : Effect.succeed(filed.assigned)
    }
    const news = yield* Effect.filter(theirs, (issue) => Effect.map(echoes(issue), (one) => !one))
    return {
      sightings: news
        // Opened since it was turned on, where the tracker says when it was made; else one it hadn't seen.
        .filter((issue) => schedule.every !== 'issueOpened' || issue.createdAt === undefined || timeOf(issue.createdAt) > timeOf(at.since))
        .map((issue) => ({
          key: `${issue.product}:${issue.ref}`,
          url: issue.url,
          title: `${issue.key} ${issue.title}`,
          named: issue.url,
          head: null,
          at: issue.createdAt ?? issue.updatedAt,
          said: said(issue),
          pullRequest: false,
          // Labelled or assigned, it was updated; asked only where there are more than a look reads.
          ...(found.next === null ? {} : { by: issue.updatedAt }),
        })),
      whole: schedule.every !== 'issueOpened' && found.next === null && found.failed.length === 0,
      failed: found.failed,
      passing: true,
      read: [],
    }
  }).pipe(
    Effect.catch((error) =>
      error instanceof PatternTooSlow ? Effect.succeed({ failed: error.message, passing: false }) : Effect.fail(error),
    ),
  )

/** What a look sights for an automation's event, on the project's repositories or its trackers. */
export const sight = (
  projectId: ProjectId,
  schedule: EventSchedule,
  at: LookAt,
): Effect.Effect<Sighted, unknown, SqlClient.SqlClient | Connections | Issues> =>
  subjectOf(schedule.every) === 'issue' ? onTrackers(projectId, schedule, at) : onHosts(projectId, schedule, at)
