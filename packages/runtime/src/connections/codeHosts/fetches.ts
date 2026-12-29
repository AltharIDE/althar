import { type CodeHost, parseLink, parseRemote, type Repository } from '@althar/connectors'
import { Context, Effect, Layer, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { RuntimeConfig } from '../../store/instance/config'
import { Connections } from '../connections'
import { forkOf, parentRemote } from '../../kit/git/forks'
import {
  commitOf,
  type FetchSource,
  fetchSpecs,
  git,
  gitOutcome,
  hostNameOf,
  namedRemotes,
  redactUrl,
  remoteHeads,
} from '../../kit/git/git'
import { Instance } from '../../store/instance/instance'
import { canonicalHost } from '../../kit/git/sshHosts'
import { ToolRefused } from '../../kit/errors/toolErrors'
import { defineTool } from '../../store/tools/toolDefinition'
import { ToolServer } from '../../agents/tools/toolServer'
import { bringToWorker } from '../../store/plans/workerExecution'

/*
 * Fetching from the code host, which only Althar reaches (ADR-011, ADR-066):
 * a branch, a tag or a pull request, into the person's repository, with
 * Althar's sign-in. Through the connection to the repository's host where
 * there is one, its header going to git through the environment, else
 * through the remote as the person's own git reaches it, as Althar fetches
 * the default branch. A branch lands where `git fetch` would put it
 * (`origin/<branch>`); a fork's pull request, which has no branch here, at
 * `refs/althar/pull/<n>`, from the host's own ref for it. Nothing is pushed,
 * no branch here moves, and no checkout changes: only refs and objects.
 *
 * Run a branch (workspace/launches/launches.ts) fetches what it runs this way; a lead asks for
 * what its worktree lacks with fetch_from_remote, since it carries no
 * sign-in of its own; and the Run menu lists what there is to run, fetched
 * fresh as it opens. A task that works on a worker has its checkout there,
 * which shares no refs with the person's repository: what its lead fetched
 * is brought there too, as its start was (store/plans/workerExecution.ts, `bringToWorker`).
 */

/** What is asked for: a remote's branch or tag by name, or a pull request by its number or link. */
export type Wanted =
  | { readonly kind: 'branch'; readonly name: string }
  | { readonly kind: 'tag'; readonly name: string }
  | { readonly kind: 'pull_request'; readonly which: string }

/** What was fetched: the commit, the ref it is at here, and what it is, in words. */
export interface Fetched {
  readonly commit: string
  /** The ref here it is at now: refs/remotes/origin/feature/x, refs/tags/v1.2, refs/althar/pull/12. */
  readonly ref: string
  /** The remote it came from, by name; for a fork's parent that is none of its remotes, the parent's path on its host. */
  readonly remote: string
  /** Its branch, where it has one: a pull request's, even a fork's. */
  readonly branch: string | null
  readonly pullRequest: { readonly number: number; readonly name: string; readonly title: string | null } | null
  /** What it is, at a glance: feature/x, v1.2, PR #12 · feature/x. */
  readonly label: string
}

/** A pull request the Run menu offers. */
export interface OfferedPullRequest {
  readonly number: number
  /** As its host writes it: PR #12, MR !12. */
  readonly name: string
  readonly title: string
  readonly branch: string
  readonly author: string | null
  readonly draft: boolean
  /** Its branch is on a fork. */
  readonly fork: boolean
}

/** What a repository offers to run, as its remote has it now. */
export interface Offered {
  readonly repository: string
  /** Its open pull requests, newest first; empty where no connection to its host lists them. */
  readonly pullRequests: ReadonlyArray<OfferedPullRequest>
  /** Its remote's branches, by name, its default first. */
  readonly branches: ReadonlyArray<string>
  /** Why it lists less than it might: its remote couldn't be reached, or no connection lists its pull requests; null where it lists all. */
  readonly note: string | null
  /** The host of its remote, by name, where no connection reaches it: its pull requests aren't listed until one does. */
  readonly unconnected: string | null
  /** The host has more open pull requests than it listed: words find them, searched there. */
  readonly more: boolean
}

/** Why Althar couldn't fetch what was asked, in words for the person or an agent. */
export class FetchRefused extends Schema.TaggedError<FetchRefused>()('FetchRefused', { message: Schema.String }) {}

/** A connected host, the repository a remote is there, and the URL and header that sign Althar in. */
interface Signed {
  readonly host: CodeHost
  readonly repository: Repository
  readonly source: FetchSource
}

/** A remote, and where to fetch it from: signed in through its host first, where Althar is connected to it, then as the person's git does. */
interface Reach {
  readonly remote: string
  readonly url: string
  readonly signed: Signed | null
  readonly sources: ReadonlyArray<FetchSource>
}

/** Branches it would be like the person meant, for a name a remote doesn't have: those sharing a word with it. */
const alike = (name: string, branches: ReadonlyArray<string>) => {
  const words = name
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter((word) => word.length > 2)
  return branches.filter((branch) => words.some((word) => branch.toLowerCase().includes(word))).slice(0, 5)
}

/** The number a pull request is asked for by, where it isn't a link: 12, #12, !12. */
const numberOf = (which: string) => {
  const found = /^[#!]?(\d+)$/.exec(which.trim())?.[1]
  return found === undefined ? null : Number(found)
}

const sameRepository = (a: ReadonlyArray<string>, b: ReadonlyArray<string>) => a.join('/').toLowerCase() === b.join('/').toLowerCase()

/** What fetching needs: the store, this computer, its connections and tools, and the runtime's config, for a task's worker. */
type Needs = SqlClient.SqlClient | Instance | Connections | ToolServer | RuntimeConfig

export class Fetches extends Context.Service<
  Fetches,
  {
    /** Fetches what is asked for into the repository, signed in as Althar: what it got, or why not. */
    fetch(repository: string, wanted: Wanted): Effect.Effect<Fetched, FetchRefused>
    /**
     * What each of the project's repositories here offers to run: its open
     * pull requests and its branches, asked of its remote now. With words,
     * only the open pull requests whose titles have them, searched on the
     * host, for those past the first listing; no branches, which are all
     * listed already.
     */
    offered(projectId: string, text?: string): Effect.Effect<ReadonlyArray<Offered>, unknown>
  }
>()('@althar/runtime/Fetches') {
  static readonly layer: Layer.Layer<Fetches, never, Needs> = Layer.effect(
    Fetches,
    Effect.gen(function* () {
      const connections = yield* Connections
      const instance = yield* Instance
      const toolServer = yield* ToolServer
      const sqlClient = yield* SqlClient.SqlClient
      const config = yield* RuntimeConfig

      /** How to reach a remote of the repository: null where it has none by that name. */
      const reachOf = (repository: string, remote: string) =>
        Effect.gen(function* () {
          const url = (yield* namedRemotes(repository).pipe(Effect.orElseSucceed(() => []))).find((one) => one.name === remote)?.url
          if (url === undefined) return null
          return yield* reachAt(remote, url, true)
        })

      /**
       * How to reach a repository at an address, said as `remote`: through its host where a connection reaches it, then, for a
       * remote of the clone (`named`), as the person's git does; a fork's parent that is none of them, only through its host.
       */
      const reachAt = (remote: string, url: string, named: boolean) =>
        Effect.gen(function* () {
          const signed = yield* Effect.gen(function* () {
            const found = yield* connections.hostOf([url], { fromCli: true })
            if (found === null) return null
            const repo = yield* found.host.repository(found.path)
            return { host: found.host, repository: repo, source: yield* found.host.pushTarget(repo) } satisfies Signed
          }).pipe(Effect.orElseSucceed(() => null))
          return {
            remote,
            url,
            signed,
            sources: [...(signed === null ? [] : [signed.source]), ...(named ? [{ url: remote, header: null }] : [])],
          } satisfies Reach
        })

      /** A fork's parent where it is none of the clone's remotes, its pull requests reached at its address: null for any other. */
      const parentAway = (remotes: Parameters<typeof forkOf>[0]) => {
        const fork = forkOf(remotes)
        return fork !== null && fork.upstream.remote === null ? fork.upstream : null
      }

      /** Why a fork's pull requests can't be read where its parent is none of its remotes and no connection reaches it. */
      const parentUnreached = (path: ReadonlyArray<string>) =>
        `Its pull requests open on ${path.join('/')}, the repository it was forked from, which none of its remotes is and no connection reaches. Add it as a remote in the repository's settings, or connect its host in Settings.`

      /** Its remote's branches, from the first way to it that answers; null where none does. */
      const headsOf = (repository: string, reach: Reach) =>
        Effect.gen(function* () {
          for (const source of reach.sources) {
            const heads = yield* remoteHeads(repository, source)
            if (heads !== null) return heads
          }
          return null
        })

      /** Fetches the first refspec that any way to the remote gives: the ref it went into, or null. */
      const fetchFirst = (repository: string, reach: Reach, specs: ReadonlyArray<{ readonly spec: string; readonly into: string }>) =>
        Effect.gen(function* () {
          for (const { spec, into } of specs)
            for (const source of reach.sources) if (yield* fetchSpecs(repository, source, [spec])) return into
          return null
        })

      const unreachable = (reach: Reach, what: string) =>
        new FetchRefused({
          message: `Althar couldn't reach ${reach.remote} (${redactUrl(reach.url)}) to fetch ${what}${reach.signed === null ? ': this computer may be offline, or git here has no sign-in for it. Connect its host in Settings, and Althar fetches with that.' : '. This computer may be offline.'}`,
        })

      /** Whether a name is one git takes for a branch or tag, never read as an option. */
      const named = (repository: string, kind: 'heads' | 'tags', name: string) =>
        Effect.gen(function* () {
          if (name === '' || name.startsWith('-') || name.startsWith('refs/')) return false
          return (yield* gitOutcome(repository, 'check-ref-format', `refs/${kind}/${name}`)).code === 0
        })

      const fetchBranch = (repository: string, name: string) =>
        Effect.gen(function* () {
          if (!(yield* named(repository, 'heads', name)))
            return yield* new FetchRefused({ message: `${name === '' ? 'That' : `“${name}”`} isn't a branch's name.` })
          const remotes = (yield* namedRemotes(repository).pipe(Effect.orElseSucceed(() => []))).map((one) => one.name)
          // A fork's branches are its own, and the ones it was forked from upstream's: origin first.
          const tried = ['origin', ...remotes.filter((one) => one !== 'origin')]
          let first: { readonly reach: Reach; readonly heads: ReadonlyArray<{ readonly name: string }> | null } | null = null
          for (const remote of tried) {
            const reach = yield* reachOf(repository, remote)
            if (reach === null) continue
            const heads = yield* headsOf(repository, reach)
            first ??= { reach, heads }
            if (heads?.some((head) => head.name === name) !== true) continue
            const into = `refs/remotes/${remote}/${name}`
            const ref = yield* fetchFirst(repository, reach, [{ spec: `+refs/heads/${name}:${into}`, into }])
            if (ref === null) return yield* unreachable(reach, name)
            return { reach, ref }
          }
          if (first === null) return yield* new FetchRefused({ message: 'The repository has no remote to fetch from.' })
          if (first.heads === null) return yield* unreachable(first.reach, name)
          const like = alike(
            name,
            first.heads.map((head) => head.name),
          )
          return yield* new FetchRefused({
            message: `${first.reach.remote} has no branch called ${name}.${like.length === 0 ? '' : ` Branches like it: ${like.join(', ')}.`}`,
          })
        })

      const fetchTag = (repository: string, name: string) =>
        Effect.gen(function* () {
          if (!(yield* named(repository, 'tags', name)))
            return yield* new FetchRefused({ message: `${name === '' ? 'That' : `“${name}”`} isn't a tag's name.` })
          const reach = yield* reachOf(repository, 'origin')
          if (reach === null) return yield* new FetchRefused({ message: 'The repository has no remote called origin to fetch from.' })
          const into = `refs/tags/${name}`
          // Not forced: a tag of the same name here that differs stays as it is.
          const ref = yield* fetchFirst(repository, reach, [{ spec: `refs/tags/${name}:${into}`, into }])
          if (ref === null)
            return yield* new FetchRefused({
              message: `Althar couldn't fetch the tag ${name} from origin: it has no such tag, a tag of that name here differs, or it couldn't be reached.`,
            })
          return { reach, ref }
        })

      /**
       * The host's own ref for a pull request, which a fork's has too (`hosting.changeRef`): Bitbucket Cloud keeps none to
       * fetch. On a host Althar can't ask, GitHub's and GitLab's are each tried.
       */
      const changeRefOf = (host: CodeHost | null, number: number) =>
        host === null
          ? [`refs/pull/${number}/head`, `refs/merge-requests/${number}/head`]
          : [host.hosting.changeRef(number)].filter((ref) => ref !== null)

      const fetchPull = (repository: string, which: string) =>
        Effect.gen(function* () {
          const remotes = yield* namedRemotes(repository).pipe(Effect.orElseSucceed(() => []))
          // A fork's pull requests open where it was forked from, by whatever name the clone has it; where none has it, at its
          // address through its host, never the fork's own instead.
          const away = parentAway(remotes)
          const remote = away === null ? (parentRemote(forkOf(remotes)) ?? 'origin') : away.path.join('/')
          const reach = away === null ? yield* reachOf(repository, remote) : yield* reachAt(remote, away.url, false)
          if (reach === null) return yield* new FetchRefused({ message: `The repository has no remote called ${remote} to fetch from.` })
          if (away !== null && reach.signed === null) return yield* new FetchRefused({ message: parentUnreached(away.path) })
          const asked = which.trim()
          let number = numberOf(asked)
          if (number === null && /^https?:\/\//i.test(asked)) {
            const resolved = yield* connections.resolve(asked).pipe(Effect.orElseSucceed(() => null))
            const ref = resolved?.ref ?? parseLink(asked)
            if (ref?.kind !== 'change') return yield* new FetchRefused({ message: 'That link isn’t to a pull request.' })
            // Its host and its repository both the remote's: a link elsewhere with the same number is another change.
            const here = parseRemote(yield* connections.reached(reach.url).pipe(Effect.orElseSucceed(() => reach.url)))
            if (here === null)
              return yield* new FetchRefused({
                message: `That link is to ${ref.host}, and ${remote} isn't on a code host Althar can tell. Give the pull request's number.`,
              })
            if (canonicalHost(here.host) !== canonicalHost(ref.host) || !sameRepository(here.path, ref.path))
              return yield* new FetchRefused({
                message: `That pull request is on ${ref.host}/${ref.path.join('/')}, not ${here.host}/${here.path.join('/')}.`,
              })
            number = ref.number
          }
          if (number === null) return yield* new FetchRefused({ message: 'Give the pull request’s number, as #12, or its link.' })
          const signed = reach.signed
          const change =
            signed === null ? null : yield* signed.host.change(signed.repository, number).pipe(Effect.orElseSucceed(() => null))
          const name = signed === null ? `PR #${number}` : `${signed.host.words.short} ${signed.host.words.prefix}${number}`
          if (signed !== null && change === null)
            return yield* new FetchRefused({
              message: `${name} isn’t on ${signed.repository.path.join('/')}, or Althar’s sign-in can’t see it.`,
            })
          // Its branch, where it is the repository's own; else, as for a fork's, the host's own ref for it.
          const own = change !== null && change.headRepository === null
          const into = `refs/althar/pull/${number}`
          // A parent that is no remote of the clone has no remote-tracking branches: its branch goes where the host's ref would.
          const ownInto = own ? (away === null ? `refs/remotes/${remote}/${change.source}` : into) : into
          const specs = [
            ...(own ? [{ spec: `+refs/heads/${change.source}:${ownInto}`, into: ownInto }] : []),
            ...changeRefOf(signed?.host ?? null, number).map((from) => ({ spec: `+${from}:${into}`, into })),
          ]
          const onFork = new FetchRefused({
            message: `${name}’s branch is on a fork, and Althar can’t fetch a fork’s pull request from this host yet.`,
          })
          if (specs.length === 0) return yield* onFork
          const ref = yield* fetchFirst(repository, reach, specs)
          if (ref === null) {
            // A fork's whose host may not keep its ref (Data Center's goes with a declined one, or is hidden) can't be fetched here.
            if (!own && signed !== null && !signed.host.hosting.refsKept) return yield* onFork
            // Reached, with no connection to ask: it has no such pull request, as far as its refs say.
            const reached = change === null && (yield* headsOf(repository, reach)) !== null
            return yield* reached
              ? new FetchRefused({
                  message: `${remote} has no pull request #${number} Althar can fetch. Connect its host in Settings, and Althar fetches with that.`,
                })
              : unreachable(reach, name)
          }
          return {
            reach,
            ref,
            pullRequest: { number, name, title: change?.title ?? null },
            branch: change?.source ?? null,
          }
        })

      const fetch = (repository: string, wanted: Wanted): Effect.Effect<Fetched, FetchRefused> =>
        Effect.gen(function* () {
          if (wanted.kind === 'pull_request') {
            const got = yield* fetchPull(repository, wanted.which)
            return {
              commit: yield* commitOf(repository, got.ref),
              ref: got.ref,
              remote: got.reach.remote,
              branch: got.branch,
              pullRequest: got.pullRequest,
              label: got.branch === null ? got.pullRequest.name : `${got.pullRequest.name} · ${got.branch}`,
            }
          }
          const name = wanted.name.trim()
          const got = wanted.kind === 'branch' ? yield* fetchBranch(repository, name) : yield* fetchTag(repository, name)
          return {
            commit: yield* commitOf(repository, got.ref),
            ref: got.ref,
            remote: got.reach.remote,
            branch: wanted.kind === 'branch' ? name : null,
            pullRequest: null,
            label: name,
          }
        }).pipe(
          Effect.catchTag('GitFailed', () =>
            Effect.fail(new FetchRefused({ message: 'Althar fetched it, but git can’t read the commit it got. Try again.' })),
          ),
        )

      /** How many open pull requests a listing reads, newest first. */
      const LISTED = 50

      const offered = (projectId: string, text?: string) =>
        Effect.gen(function* () {
          const bindings = yield* sqlClient<{ name: string; base: string | null; repository: string }>`
            SELECT b.display_name AS name, b.default_base_ref AS base, l.path AS repository
            FROM repository_bindings b
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
            WHERE b.project_id = ${projectId} AND b.detached_at IS NULL
            ORDER BY b.created_at, b.rowid`
          return yield* Effect.forEach(
            bindings,
            (binding) =>
              Effect.gen(function* () {
                const words = text?.trim() ?? ''
                const remotes = yield* namedRemotes(binding.repository).pipe(Effect.orElseSucceed(() => []))
                const origin = yield* reachOf(binding.repository, 'origin')
                const heads = origin === null ? null : words !== '' ? [] : yield* headsOf(binding.repository, origin)
                const base = binding.base ?? 'main'
                const branches = (heads ?? [])
                  .map((head) => head.name)
                  .toSorted((a, b) => (a === base ? -1 : b === base ? 1 : a.localeCompare(b)))
                // A fork's pull requests are where it was forked from: at its address through its host, where none of its remotes is it.
                const away = parentAway(remotes)
                const parent = parentRemote(forkOf(remotes))
                const toward =
                  away !== null
                    ? yield* reachAt(away.path.join('/'), away.url, false)
                    : parent === null
                      ? origin
                      : yield* reachOf(binding.repository, parent)
                const signed = toward?.signed ?? null
                const listed =
                  signed === null
                    ? null
                    : yield* signed.host
                        .listChanges(signed.repository, { state: 'open', limit: LISTED, ...(words === '' ? {} : { text: words }) })
                        .pipe(Effect.orElseSucceed(() => null))
                // A host Althar has no connection to is named, to connect; a listing that failed on a connected one is only said.
                const unconnected = origin !== null && origin.signed === null && signed === null ? hostNameOf(origin.url) : null
                return {
                  repository: binding.name,
                  pullRequests: (listed?.changes ?? []).map((change) => ({
                    number: change.number,
                    name: `${signed?.host.words.short ?? 'PR'} ${signed?.host.words.prefix ?? '#'}${change.number}`,
                    title: change.title,
                    branch: change.source,
                    author: change.author?.login ?? null,
                    draft: change.draft,
                    fork: change.forkOwner !== null || (change.headRepository !== undefined && change.headRepository !== null),
                  })),
                  branches,
                  note:
                    heads === null
                      ? `Althar couldn't reach ${binding.name}'s remote: this computer may be offline, or its host isn't connected.`
                      : away !== null && signed === null
                        ? `${binding.name}: ${parentUnreached(away.path)}`
                        : listed === null && unconnected === null
                          ? `${binding.name}'s pull requests couldn't be listed just now.`
                          : null,
                  unconnected,
                  more: listed?.more ?? false,
                } satisfies Offered
              }),
            { concurrency: 4 },
          )
        })

      /* ---- What a lead can ask for ---- */

      const Asked = Schema.Struct({
        branch: Schema.optional(Schema.String),
        tag: Schema.optional(Schema.String),
        pull_request: Schema.optional(Schema.Union([Schema.String, Schema.Number])),
        repository: Schema.optional(Schema.String),
      })

      const fetchTool = defineTool({
        name: 'fetch_from_remote',
        roles: 'lead',
        description:
          "Fetches a branch, a tag or a pull request from the code host into your repository, as Althar, with its own sign-in: you carry none, so `git fetch` and `git pull` that need one fail in your worktree, sandboxed or not. Give one of branch (its name on the remote), tag, or pull_request (its number or link). A branch lands at origin/<branch>, current, as `git fetch` would put it; a pull request's own branch there too, and a fork's at refs/althar/pull/<number>. It says the commit it got. Nothing is pushed, and no branch of yours moves: check it out or merge it yourself. In a task of several repositories, say which, as repository.",
        input: {
          type: 'object',
          properties: {
            branch: { type: 'string', description: 'A branch on the remote, such as feature/find-a-pro.' },
            tag: { type: 'string' },
            pull_request: { type: ['string', 'integer'], description: 'Its number, as 12 or #12, or its link.' },
            repository: { type: 'string' },
          },
        },
        decode: Asked,
        call: (asked, access) =>
          Effect.gen(function* () {
            if (access.taskId === null) return yield* new ToolRefused({ message: 'This tool is for a task’s lead.' })
            const wanted: ReadonlyArray<Wanted> = [
              ...(asked.branch === undefined ? [] : [{ kind: 'branch' as const, name: asked.branch }]),
              ...(asked.tag === undefined ? [] : [{ kind: 'tag' as const, name: asked.tag }]),
              ...(asked.pull_request === undefined ? [] : [{ kind: 'pull_request' as const, which: String(asked.pull_request) }]),
            ]
            const [one] = wanted
            if (one === undefined || wanted.length > 1)
              return yield* new ToolRefused({ message: 'Give one of branch, tag or pull_request.' })
            // Into the person's repository, which the worktree shares its refs with: Althar's git never runs in the lead's.
            const places = yield* sqlClient<{ name: string; slug: string; repository: string; worktree: string }>`
              SELECT b.display_name AS name, b.slug, l.path AS repository, w.path AS worktree
              FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
              JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
              WHERE w.task_id = ${access.taskId} AND w.device_id = ${instance.deviceId} AND w.access = 'write'
              ORDER BY b.created_at, b.rowid`.pipe(Effect.orElseSucceed(() => []))
            const wantedName = asked.repository?.trim().toLowerCase()
            const chosen =
              wantedName === undefined
                ? places
                : places.filter((place) => place.name.toLowerCase() === wantedName || place.slug === wantedName)
            const [place] = chosen
            if (place === undefined)
              return yield* new ToolRefused({
                message:
                  places.length === 0
                    ? 'Your task has no repository here to fetch into.'
                    : `There's no repository called ${asked.repository} in the task. Its repositories: ${places.map((one) => one.name).join(', ')}.`,
              })
            if (chosen.length > 1)
              return yield* new ToolRefused({
                message: `Say which repository, as repository: ${places.map((one) => one.name).join(', ')}.`,
              })
            const got = yield* fetch(place.repository, one).pipe(
              Effect.mapError((refused) => new ToolRefused({ message: refused.message })),
            )
            const subject = yield* git(place.repository, 'log', '-1', '--format=%s', got.commit).pipe(Effect.orElseSucceed(() => ''))
            const short = got.commit.slice(0, 12)
            const at = got.ref.replace(/^refs\/remotes\//, '').replace(/^refs\/tags\//, '')
            const what =
              got.pullRequest === null
                ? got.label
                : `${got.pullRequest.name}${got.pullRequest.title === null ? '' : ` (${got.pullRequest.title})`}`
            const switching =
              got.ref.startsWith('refs/remotes/') && got.branch !== null
                ? `To work on it: \`git switch -c ${got.branch} ${at} --no-track\`.`
                : `To look at it: \`git switch --detach ${short}\`.`
            // Working on a worker, its checkout there has it too, as the workspace has it now.
            const there = yield* bringToWorker(access.taskId, place.worktree, [{ name: got.ref, commit: got.commit }]).pipe(
              Effect.provideService(RuntimeConfig, config),
              Effect.provideService(SqlClient.SqlClient, sqlClient),
              Effect.result,
            )
            const fetched = `Fetched ${what} from ${got.remote}: ${at} is at ${short}${subject === '' ? '' : ` (${subject})`}`
            if (there._tag === 'Failure')
              return yield* new ToolRefused({
                message: `${fetched} on the workspace, but couldn’t bring it to your checkout on the worker: ${there.failure} Don’t fetch it there yourself: it carries no sign-in.`,
              })
            return `${fetched}${there.success === null ? '' : ' in your checkout on the worker'}. ${switching}`
          }),
      })

      yield* toolServer.serve([fetchTool])

      return Fetches.of({
        fetch,
        offered: (projectId, text) => offered(projectId, text),
      })
    }),
  )
}
