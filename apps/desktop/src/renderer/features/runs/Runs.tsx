import type { Launch, OfferedRefs, ProjectRepository, RepositoryScript, Runnable } from '@althar/contracts'
import {
  type AddWay,
  type BranchChoice,
  choiceKey,
  RunButton,
  runButtonText,
  type RunPlace,
  RunPlacePicker,
  type RunRepository,
  type RunTarget,
  type RunTargetRun,
} from '@althar/ui/chrome'
import { Room } from '@althar/ui/foundations'
import { AddRunnable, EditRunnable, type ListedRunnable, Runnables } from '@althar/ui/setup'
import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { useEffect, useRef, useState } from 'react'

import { messageOf, type RunRef } from '../../data/client'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { addressOf, onOf } from '../../shared/tasks/running'
import { useWorkToward } from '../../shared/repositories/useWorkToward'
import { ago, running } from '../../shared/words/time'
import { openCoordinator } from '../../shared/composer/openCoordinator'
import { askInDraft, type RunsModel, useRuns } from './useRuns'
import { runOpenedOf, usePageOpener } from '../browser/opener'
import { footStoreOf } from '../foot/store'

/*
 * What a project runs, from the top of its screen or a task's bar (ADR-090):
 * the Run button, which only opens its list, each line started and stopped
 * there. In a task, what runs is the task's, in its worktree. On the project,
 * where it runs is picked beside it, as a branch is, and stays picked: the
 * default branch, a task's worktree, or a branch or pull request the remote
 * has, which Althar fetches as it runs, in a copy of its own (ADR-066); while
 * it fetches, and when it couldn't, the line says so. A branch picked there
 * is the project's Work toward too (ADR-093): what new tasks work toward, and
 * what Run's own place runs a copy of; a task or a pull request is only where
 * Run runs. A name the remote doesn't have is made there, from the default
 * branch. A run going on the old branch keeps going there until it stops,
 * and the list says so. Adding something to
 * run, the whole list, and changing one open from it or from the project's
 * settings. What runs is said here, not over the composer.
 */

/** How long a run that hasn't said where it answers is taken as starting; after, as running with no address, as an app's window. */
export const STARTING_FOR = 10_000

/** How long after its start answered a run that shows as starting waits for a launch that never shows. */
const NEVER = 60_000

/** A run as the button says it: starting, up where it answers, or how it ended by itself; a stopped one is gone. */
const runOf = (launch: Launch, now: string): RunTargetRun =>
  launch.ended !== null
    ? { state: 'ended', code: launch.ended.code, since: ago(launch.ended.at, new Date(now)) }
    : launch.url !== null
      ? { state: 'running', url: addressOf(launch.url, launch.shown), ...onOf(launch.workerId), since: running(launch.startedAt, now) }
      : Date.parse(now) - Date.parse(launch.startedAt) < STARTING_FOR
        ? { state: 'starting' }
        : { state: 'running', ...onOf(launch.workerId), since: running(launch.startedAt, now) }

export const text = {
  /** At the foot of where Run runs: a branch picked there is the project's (ADR-093). */
  picks: 'A branch picked here is what new tasks work toward too. A task or pull request is only where Run runs.',
  /** Work toward moved while something runs on the old branch's copy. */
  runsOn: (names: ReadonlyArray<string>, where: string, next: string) =>
    `${names.join(', ')} ${names.length === 1 ? 'runs' : 'run'} on ${where} until stopped. The next run takes ${next}.`,
}

/** The default branch, where the project's Run runs until another place is picked. */
export const MAIN: RunPlace = { key: 'main', kind: 'main', label: 'main' }

/** Said of several repositories that go different ways: which one moved, and how many stay on their defaults. */
export const mixText = {
  /** None moved, and their defaults differ. */
  defaults: 'Default branches',
  one: (repository: string, branch: string, rest: number) => `${repository}: ${branch} · ${rest} on ${rest === 1 ? 'default' : 'defaults'}`,
  several: (moved: number, rest: number) => `${moved} moved · ${rest} on ${rest === 1 ? 'default' : 'defaults'}`,
  all: (moved: number) => `${moved} repositories moved`,
}

/** The branch a repository's Run copies: the one its project works toward in it, else its default. */
const branchOf = (one: Pick<ProjectRepository, 'defaultBranch' | 'workToward'>) => one.workToward ?? one.defaultBranch ?? MAIN.label

/**
 * Where a run with no task runs, by name. While one runs there, the branch
 * its copy is of, as it says: the copy stays as it was until nothing runs
 * there, even where Work toward has moved since. Otherwise the branch the
 * project works toward (ADR-093), which the next run copies, else its default
 * branch; with repositories that go different ways, a sum of them (the one moved off its default, and how many stay).
 */
export const mainOf = (
  repositories: ReadonlyArray<Pick<ProjectRepository, 'defaultBranch' | 'workToward'> & { readonly name?: string }> | undefined,
  launches: ReadonlyArray<Launch> = [],
): RunPlace => {
  const names = [...new Set((repositories ?? []).map(branchOf))]
  if (names.length <= 1) {
    const running = launches.find((launch) => launch.taskId === null && launch.branch == null && launch.ended === null)
    const label = running?.where ?? names[0]
    return label === undefined ? MAIN : { ...MAIN, label }
  }
  // Repositories that go different ways: no one branch is the word. Those moved off their defaults are said by name.
  const moved = (repositories ?? []).filter((one) => one.workToward != null && one.workToward !== one.defaultBranch)
  const rest = (repositories?.length ?? 0) - moved.length
  const [first] = moved
  const label =
    first === undefined
      ? mixText.defaults
      : moved.length === 1
        ? mixText.one(first.name ?? '', branchOf(first), rest)
        : rest === 0
          ? mixText.all(moved.length)
          : mixText.several(moved.length, rest)
  return { ...MAIN, label, several: true }
}

/** A pull request's number in what a run of it was fetched as: PR #12 · feature/x, MR !12. */
const pullNumber = (label: string) => {
  const found = /^(?:\S+ )?[#!](\d+)(?: · |$)/.exec(label)?.[1]
  return found === undefined ? null : Number(found)
}

/**
 * Whether a run is at a place: the default branch's, a task's, or one fetched of that pull request or branch. A run
 * doesn't say its repository, so where the project has several, `repository` is its runnable's: a branch of the same
 * name in another repository is another place.
 */
export const runsAt = (launch: Launch, place: RunPlace, repository?: string) => {
  if (place.kind === 'main') return launch.taskId === null && launch.branch == null
  if (place.kind === 'task') return launch.taskId === place.key.slice('task:'.length)
  if (launch.taskId !== null || launch.branch == null) return false
  const choice = place.choice
  if (repository !== undefined && choice?.repository !== undefined && choice.repository !== repository) return false
  if (choice?.kind === 'pull') return pullNumber(launch.branch) === choice.number
  return choice?.kind === 'branch' && pullNumber(launch.branch) === null && launch.branch === choice.branch
}

/** The place a run is at, from what it says of itself, and the repository of its runnable where the project has several. */
export const placeOfLaunch = (launch: Launch, repository?: string): RunPlace => {
  const of = repository === undefined ? {} : { repository }
  if (launch.taskId !== null) return { key: `task:${launch.taskId}`, kind: 'task', label: launch.where }
  if (launch.branch == null) return MAIN
  const number = pullNumber(launch.branch)
  if (number === null) {
    const choice: BranchChoice = { kind: 'branch', branch: launch.branch, ...of }
    return { key: choiceKey(choice), kind: 'branch', label: launch.branch, choice }
  }
  const [name = launch.branch, branch] = launch.branch.split(' · ')
  const choice: BranchChoice = { kind: 'pull', number, name, title: branch ?? name, ...(branch === undefined ? {} : { branch }), ...of }
  return { key: choiceKey(choice), kind: 'pull', label: name, ...(branch === undefined ? {} : { detail: branch }), choice }
}

/** A run asked for on a branch or pull request, until it runs: fetching, or what went wrong. */
export type Attempt =
  | { readonly state: 'fetching' }
  /** A press, before the runtime says a run exists: `seen` are the runs there were when it was pressed, which a launch it hasn't seen replaces. */
  | {
      readonly state: 'starting'
      readonly seen: ReadonlyArray<string>
      readonly token: number
      readonly runnableId: string
      readonly place: RunPlace
    }
  | { readonly state: 'unfetched'; readonly why: string; readonly at: string }

/** The same pull request or branch, whatever repository either says: a run's place says none. */
const sameRef = (one: RunPlace, other: RunPlace) => {
  const [a, b] = [one.choice, other.choice]
  if (a === undefined || b === undefined) return false
  if (a.repository !== undefined && b.repository !== undefined && a.repository !== b.repository) return false
  return a.kind === 'pull' ? b.kind === 'pull' && a.number === b.number : b.kind === 'branch' && a.branch === b.branch
}

/** An attempt's key: the place and what it runs. */
const attemptKey = (place: RunPlace, runnableId: string) => `${place.key}\n${runnableId}`

/** What the project runs at a place, each with its run there: one fetching or that couldn't be, else the one going, else the last. */
export const targetsOf = (
  runnables: ReadonlyArray<Runnable>,
  launches: ReadonlyArray<Launch>,
  place: RunPlace,
  now: string,
  attempts: ReadonlyMap<string, Attempt> = new Map(),
): ReadonlyArray<RunTarget> =>
  // A pull request or branch is one repository's: only what that repository runs can run there.
  runnables
    .filter((one) => place.choice?.repository === undefined || one.repository === place.choice.repository)
    .map((one) => {
      const attempt = attempts.get(attemptKey(place, one.id))
      const mine = launches.filter((launch) => launch.runnableId === one.id && runsAt(launch, place, one.repository))
      const here = mine.find((launch) => launch.ended === null) ?? mine.at(-1)
      const run: RunTargetRun | undefined =
        attempt?.state === 'fetching'
          ? { state: 'fetching' }
          : attempt?.state === 'unfetched'
            ? { state: 'unfetched', why: attempt.why, since: ago(attempt.at, new Date(now)) }
            : attempt?.state === 'starting' && (here === undefined || attempt.seen.includes(here.id))
              ? // No launch yet: nothing to stop until there is.
                { state: 'starting', pending: true }
              : here === undefined
                ? undefined
                : runOf(here, now)
      return {
        id: one.id,
        ...(one.name === null ? {} : { name: one.name }),
        command: one.command,
        from: one.from,
        ...(run === undefined ? {} : { run }),
      }
    })

/** Where the project's Run runs, kept per project on this Mac, so it stays picked. */
const placeKey = (projectId: string) => `althar.runOn.${projectId}`

const readPlace = (projectId: string): RunPlace => {
  try {
    const kept = JSON.parse(window.localStorage.getItem(placeKey(projectId)) ?? 'null') as RunPlace | null
    return kept !== null && typeof kept.key === 'string' && typeof kept.label === 'string' ? kept : MAIN
  } catch {
    return MAIN
  }
}

const keepPlace = (projectId: string, place: RunPlace) => {
  try {
    const { running: _running, failed: _failed, ...kept } = place
    window.localStorage.setItem(placeKey(projectId), JSON.stringify(kept))
  } catch {
    // Not kept: it is picked until the window reloads.
  }
}

/** A script by its place: its repository, its package and its name. */
const scriptId = (script: RepositoryScript) => `${script.repository}:${script.package}:${script.name}`

/** What runs a command in a repository: the same command in another is another to run. */
const runsAs = (repository: string, command: string) => `${repository}\n${command}`

/** Which of the dialogs for what a project runs is open: adding one, a way, the whole list, or changing one. */
export type RunDialog =
  | { readonly kind: 'add'; readonly way: AddWay }
  | { readonly kind: 'list' }
  | { readonly kind: 'edit'; readonly id: string }
  | null

export interface RunDialogsModel {
  readonly runs: RunsModel
  readonly showing: RunDialog
  /** Opens one, or closes them with null: each says only what went wrong in it, and adding reads the repository's scripts. */
  readonly show: (next: RunDialog) => void
  /**
   * Asks the coordinator to work out what the project runs: its conversation, at once, the ask in its composer unsent,
   * after what the person had written there, for them to change or send. Any dialog open closes.
   */
  readonly ask: () => void
}

/** The dialogs for what a project runs, wherever they open from: Run's list, or the project's settings. */
export const useRunDialogs = (projectId: string, runnables: ReadonlyArray<Runnable> | null = null): RunDialogsModel => {
  const runs = useRuns({ projectId, runnables })
  const [showing, setShowing] = useState<RunDialog>(null)
  const navigate = useNavigate()
  return {
    runs,
    showing,
    show: (next) => {
      runs.dismissError()
      setShowing(next)
      if (next?.kind === 'add') void runs.readScripts()
    },
    ask: () => {
      setShowing(null)
      askInDraft(projectId)
      openCoordinator(projectId)
      void navigate({ to: '/projects/$projectId', params: { projectId }, search: { room: Room.Talk } })
    },
  }
}

/**
 * What the dialogs open on: adding something to run, three ways; the whole
 * list; and changing one, which goes back to `afterEdit` once kept, removed
 * or closed: the list it was opened from, or nothing where the list is on
 * the page.
 */
export function RunDialogs({
  projectId,
  project,
  runnables,
  dialogs,
  afterEdit,
}: {
  readonly projectId: string
  /** The project's name, for the list's title. */
  readonly project: string
  readonly runnables: ReadonlyArray<Runnable>
  readonly dialogs: RunDialogsModel
  readonly afterEdit: RunDialog
}) {
  const { client } = useServices()
  const repositories = (useQuery(reads(client).repositories(projectId)).data ?? []).map((one) => one.name)
  const { runs: model, showing, show, ask } = dialogs
  const close = () => show(null)
  const error = model.error === null ? {} : { error: model.error }
  // As the person left them: one removed gone at once.
  const listed = model.shown ?? runnables
  const ids = listed.map((one) => one.id)
  const kept = new Set(listed.map((one) => runsAs(one.repository, one.command)))
  const fresh = model.scripts?.filter((script) => !kept.has(runsAs(script.repository, script.command))) ?? null
  const editing = showing?.kind === 'edit' ? listed.find((one) => one.id === showing.id) : undefined

  return (
    <>
      {showing?.kind === 'add' && (
        <AddRunnable
          way={showing.way}
          repositories={repositories}
          scripts={
            fresh?.map((script) => ({
              id: scriptId(script),
              command: script.command,
              body: script.body,
              // With more than one repository, the same script can be in each: each says which.
              ...(repositories.length > 1 ? { repository: script.repository } : {}),
            })) ?? null
          }
          // oxlint-disable-next-line althar/press-at-once -- A form the runtime checks: it stays open, busy, until kept, so a refusal lands at its field.
          onAdd={async ({ name, command, repository }) => {
            if (await model.keep({ name, command, ...(repository === null ? {} : { repository }) })) close()
          }}
          // oxlint-disable-next-line althar/press-at-once -- A form the runtime checks: it stays open, busy, until kept, so a refusal lands at its field.
          onAddScripts={async (picked) => {
            if (await model.keepScripts((fresh ?? []).filter((script) => picked.includes(scriptId(script))))) close()
          }}
          // In the coordinator's composer, unsent: the person changes or sends it there.
          onAsk={ask}
          onClose={close}
          busy={model.busy}
          {...error}
        />
      )}
      {showing?.kind === 'list' && (
        <Runnables
          project={project}
          runnables={listed.map(listedOf)}
          onOrder={(next) => void model.order(next)}
          onDefault={(id) => void model.order([id, ...ids.filter((one) => one !== id)])}
          onEdit={(id) => show({ kind: 'edit', id })}
          onRemove={(id) => model.drop(id)}
          onAdd={() => show({ kind: 'add', way: 'type' })}
          onClose={close}
          {...error}
        />
      )}
      {editing !== undefined && (
        <EditRunnable
          name={editing.name}
          command={editing.command}
          own={editing.own}
          from={editing.from}
          repository={editing.repository}
          repositories={repositories.length > 0 ? repositories : [editing.repository]}
          // oxlint-disable-next-line althar/press-at-once -- A form the runtime checks: it stays open, busy, until kept, so a refusal lands at its field.
          onSave={async ({ name, command, repository }) => {
            if (await model.keep({ id: editing.id, name, command, repository })) show(afterEdit)
          }}
          // Gone at once, and back to where it was opened from; where it couldn't be removed, that list says why.
          onRemove={() => {
            model.drop(editing.id)
            show(afterEdit)
          }}
          onClose={() => show(afterEdit)}
          busy={model.busy}
          {...error}
        />
      )}
    </>
  )
}

/** One of what the project runs, as the list shows it: where it runs, and who said how. */
export const listedOf = (one: Runnable): ListedRunnable => ({
  id: one.id,
  ...(one.name === null ? {} : { name: one.name }),
  command: one.command,
  about: `${one.repository} · ${runButtonText.from[one.from]}`,
  from: one.from,
})

/** What the repositories offer, as the picker lists it: each one's pull requests, then its branches, saying which repository where there are several. */
export const choicesOf = (offered: ReadonlyArray<OfferedRefs>): BranchChoice[] => {
  const several = offered.length > 1
  const of = (repository: string) => (several ? { repository } : {})
  return [
    ...offered.flatMap((one) =>
      one.pullRequests.map((pull): BranchChoice => ({
        kind: 'pull',
        number: pull.number,
        name: pull.name,
        title: pull.title,
        branch: pull.branch,
        ...(pull.author === null ? {} : { author: pull.author }),
        draft: pull.draft,
        fork: pull.fork,
        ...of(one.repository),
      })),
    ),
    ...offered.flatMap((one) => one.branches.map((branch): BranchChoice => ({ kind: 'branch', branch, ...of(one.repository) }))),
  ]
}

/** A choice, as a run of it is asked for. */
const refOf = (choice: BranchChoice): RunRef => ({
  ...(choice.kind === 'pull' ? { pullRequest: String(choice.number) } : { branch: choice.branch }),
  ...(choice.repository === undefined ? {} : { repository: choice.repository }),
})

/** Words worth searching the host for: a few letters, not a number, which runs that pull request as it is. */
const searchable = (words: string) => words.length >= 2 && !/^[#!]?\d+$/.test(words)

/**
 * The switcher of where the project's Run runs: what the remotes have, asked
 * as it opens, so it's fresh; where a host has more open pull requests than
 * it listed, what is typed searched there a moment after, and those it finds
 * added.
 */
function PlaceSwitcher({
  projectId,
  current,
  places,
  onPick,
  onCreate,
  createFrom,
  repositories,
  about,
  onConnect,
}: {
  readonly projectId: string
  readonly current: RunPlace
  readonly places: ReadonlyArray<RunPlace>
  readonly onPick: (place: RunPlace) => void
  readonly onCreate: (branch: string, repository?: string) => void
  readonly createFrom: string | undefined
  /** The project's repositories and the branch each one's Run copies, where it has several. */
  readonly repositories: ReadonlyArray<RunRepository> | undefined
  /** Opens where a code host is connected. */
  readonly onConnect: (() => void) | undefined
  /** A line at the list's foot, where the remote has nothing to say: what a branch picked here does. */
  readonly about: string
}) {
  const { client } = useServices()
  const [open, setOpen] = useState(false)
  // Never from the cache: a branch pushed a moment ago is what the person came for.
  const offered = useQuery({
    queryKey: ['runnable-refs', projectId],
    queryFn: () => client.getRunnableRefs({ projectId }),
    enabled: open,
    staleTime: 0,
    gcTime: 0,
    refetchOnWindowFocus: false,
  })
  const [query, setQuery] = useState('')
  const [words, setWords] = useState('')
  useEffect(() => {
    const later = setTimeout(() => setWords(query.trim()), 250)
    return () => clearTimeout(later)
  }, [query])
  const more = offered.data?.some((one) => one.more) ?? false
  const searched = useQuery({
    queryKey: ['runnable-refs', projectId, words],
    queryFn: () => client.getRunnableRefs({ projectId, text: words }),
    enabled: open && more && searchable(words),
    staleTime: 30_000,
    refetchOnWindowFocus: false,
  })
  const searching = more && searchable(query.trim()) && (query.trim() !== words || searched.isFetching)
  const note = (offered.isError ? messageOf(offered.error) : offered.data?.find((one) => one.note !== null)?.note) ?? about
  const listed = offered.data === undefined ? [] : choicesOf(offered.data)
  const found = more && searchable(words) && searched.data !== undefined ? choicesOf(searched.data) : []
  const keys = new Set(listed.map(choiceKey))
  // Hosts Althar has no connection to, named once whatever the number of repositories on each.
  const hosts = [...new Set(offered.data?.flatMap((one) => (one.unconnected === null ? [] : [one.unconnected])) ?? [])]
  return (
    <RunPlacePicker
      current={current}
      places={places}
      remote={
        offered.isError ? [] : offered.data === undefined ? null : [...listed, ...found.filter((choice) => !keys.has(choiceKey(choice)))]
      }
      note={note}
      searching={searching}
      query={query}
      onQueryChange={setQuery}
      onPick={onPick}
      onCreate={onCreate}
      {...(createFrom === undefined ? {} : { createFrom })}
      {...(repositories === undefined ? {} : { repositories })}
      hosts={hosts}
      {...(onConnect === undefined ? {} : { onConnect })}
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        if (!next) setQuery('')
      }}
    />
  )
}

/** What runs at a place, and what failed there, as the switcher says it. */
const saidAt = (
  place: RunPlace,
  runnables: ReadonlyArray<Runnable>,
  launches: ReadonlyArray<Launch>,
  attempts: ReadonlyMap<string, Attempt>,
  several: boolean,
) => {
  const repositoryOf = (launch: Launch) => (several ? runnables.find((one) => one.id === launch.runnableId)?.repository : undefined)
  const nameOf = (id: string | null) => {
    const one = runnables.find((runnable) => runnable.id === id)
    return one?.name ?? one?.command ?? ''
  }
  const here = launches.filter((launch) => runsAt(launch, place, repositoryOf(launch)))
  const failed = [
    ...here
      .filter((launch) => launch.ended !== null && launch.ended.code !== 0)
      .map((launch) => `${nameOf(launch.runnableId)} exited${launch.ended?.code == null ? '' : ` ${launch.ended.code}`}`),
    ...runnables
      .filter((one) => attempts.get(attemptKey(place, one.id))?.state === 'unfetched')
      .map((one) => `${nameOf(one.id)} couldn’t be fetched`),
  ]
  const live = here.filter((launch) => launch.ended === null).map((launch) => nameOf(launch.runnableId))
  return {
    ...place,
    ...(live.length === 0 ? {} : { running: live }),
    ...(failed.length === 0 ? {} : { failed: failed.length === 1 ? failed[0]! : `${failed.length} failed` }),
  }
}

export function Runs({
  projectId,
  project,
  taskId,
  tasks = null,
  runnables,
  launches,
  now,
  onRun,
  onStop,
  onClear,
  onRunRef,
  onConnect,
}: {
  readonly projectId: string
  /** The project's name, for the list's title. */
  readonly project: string
  /** The task whose worktree it runs in; null on the project, where the place is picked. */
  readonly taskId: string | null
  /** On the project, the tasks it may run in, by their worktrees; null while they are read. */
  readonly tasks?: ReadonlyArray<{ readonly id: string; readonly title: string }> | null
  /** What the project runs from here, in its order. */
  readonly runnables: ReadonlyArray<Runnable>
  /** Its runs: the task's, or every one in the project. */
  readonly launches: ReadonlyArray<Launch>
  readonly now: string
  /** Runs one in a task's worktree, or with null a copy of the default branch, as the screen runs it. */
  /** Whether it went, where it says: false where the runtime refused it. */
  readonly onRun: (runnableId: string, taskId: string | null) => void | Promise<boolean | void>
  /** Stops a run, as the screen stops it. */
  readonly onStop: (launchId: string) => void
  /** Clears one that ended by itself. */
  readonly onClear: (launchId: string) => void
  /** Runs one on a branch or a pull request, in a copy of its own; throws what went wrong. Without it, only the default branch is offered. */
  readonly onRunRef?: (runnableId: string, ref: RunRef) => Promise<void>
  /** Opens where a code host is connected, from the picker's band for one that isn't. */
  readonly onConnect?: () => void
}) {
  const dialogs = useRunDialogs(projectId, runnables)
  const { client, feed, host } = useServices()
  const toward = useWorkToward(projectId)
  const repositories = useQuery(reads(client).repositories(projectId)).data
  // Each repository's Work toward as the person just picked it, while it is on its way.
  const shown = repositories?.map((one) => ({ ...one, workToward: toward.shown(one.id, one.workToward ?? null) }))
  const several = (repositories?.length ?? 0) > 1
  const main = mainOf(shown, launches)
  const [kept, setPicked] = useState(() => (taskId === null ? readPlace(projectId) : MAIN))
  // The default branch's place says the branch it runs now, whatever it was called when it was kept.
  const picked = kept.kind === 'main' ? main : kept
  const [attempts, setAttempts] = useState<ReadonlyMap<string, Attempt>>(new Map())
  const attempt = (key: string, next: Attempt | null) =>
    setAttempts((was) => {
      const now = new Map(was)
      if (next === null) now.delete(key)
      else now.set(key, next)
      return now
    })

  // In a task, its worktree; on the project, the place picked, back to the default branch where its task is gone, with nothing of it running, or it can't run one.
  const gone =
    (picked.kind === 'task' &&
      tasks !== null &&
      !tasks.some((task) => `task:${task.id}` === picked.key) &&
      !launches.some((launch) => runsAt(launch, picked))) ||
    ((picked.kind === 'pull' || picked.kind === 'branch') && onRunRef === undefined)
  const place: RunPlace = taskId !== null ? { key: `task:${taskId}`, kind: 'task', label: project } : gone ? main : picked
  const pick = (next: RunPlace) => {
    setPicked(next)
    keepPlace(projectId, next)
  }
  /** A repository by the name a branch's choice gives it, or the project's one. */
  const repositoryNamed = (name: string | undefined) =>
    name === undefined ? (repositories?.length === 1 ? repositories[0] : undefined) : repositories?.find((one) => one.name === name)
  // A branch picked is the project's Work toward, and Run runs its own place, a copy of it; one something runs on still
  // opens as a place, so what runs there can be stopped.
  const pickOrMove = (next: RunPlace) => {
    const choice = next.choice?.kind === 'branch' ? next.choice : undefined
    const repository = choice === undefined ? undefined : repositoryNamed(choice.repository)
    if (choice === undefined || repository === undefined) return pick(next)
    const fallback = repository.defaultBranch ?? MAIN.label
    toward.change(repository.id, choice.branch === fallback ? null : choice.branch)
    pick(launches.some((launch) => launch.ended === null && runsAt(launch, next)) ? next : MAIN)
  }
  const create = (branch: string, name?: string) => {
    const repository = repositoryNamed(name)
    if (repository === undefined) return
    toward.create(repository.id, branch)
    pick(MAIN)
  }
  // Where the new branch starts: the default branch, where the repositories share one.
  const defaults = [...new Set((repositories ?? []).map((one) => one.defaultBranch ?? MAIN.label))]
  // What the list's foot says: why a branch picked didn't hold; that a run goes on where it is until it stops; or what picking does.
  const staying = launches
    .filter((launch) => launch.taskId === null && launch.branch == null && launch.ended === null)
    .flatMap((launch) => {
      const one = runnables.find((runnable) => runnable.id === launch.runnableId)
      // The branch its own repository's next run takes; with one repository, the project's.
      const toward = shown?.find((each) => each.name === one?.repository) ?? (shown?.length === 1 ? shown[0] : undefined)
      return toward === undefined || branchOf(toward) === launch.where
        ? []
        : [{ launch, name: one?.name ?? one?.command ?? '', next: branchOf(toward) }]
    })
  const about =
    toward.failed?.message ??
    (staying[0] !== undefined
      ? text.runsOn(
          staying.filter((one) => one.launch.where === staying[0]!.launch.where).map((one) => one.name),
          staying[0].launch.where,
          staying[0].next,
        )
      : text.picks)

  const opener = usePageOpener()
  const live = (runnableId: string) =>
    launches.find((launch) => launch.runnableId === runnableId && runsAt(launch, place) && launch.ended === null)
  const ended = (runnableId: string) =>
    launches.findLast((launch) => launch.runnableId === runnableId && runsAt(launch, place) && launch.ended !== null)

  const pressed = useRef(0)
  const lose = (key: string, token: number) =>
    setAttempts((was) => {
      const now = was.get(key)
      if (now?.state !== 'starting' || now.token !== token) return was
      const next = new Map(was)
      next.delete(key)
      return next
    })
  /**
   * What shows as starting stays until its launch shows (below), or its start is known to have failed; a start that
   * answered and never shows a launch lets go after a long while. One pressed again since is left alone.
   */
  const holdStart = (key: string, token: number, started: void | Promise<boolean | void>) => {
    void Promise.resolve(started).then(
      (went) => {
        if (went === false) lose(key, token)
        else setTimeout(() => lose(key, token), NEVER)
      },
      () => lose(key, token),
    )
  }
  // A start whose launch the runtime has now shown is that launch's to tell.
  useEffect(() => {
    setAttempts((was) => {
      let next: Map<string, Attempt> | null = null
      for (const [key, one] of was) {
        if (one.state !== 'starting') continue
        const shown = launches.some(
          (launch) =>
            launch.runnableId === one.runnableId &&
            !one.seen.includes(launch.id) &&
            runsAt(launch, one.place, runnables.find((r) => r.id === one.runnableId)?.repository),
        )
        if (!shown) continue
        next ??= new Map(was)
        next.delete(key)
      }
      return next ?? was
    })
  }, [launches, runnables])

  const run = (runnableId: string) => {
    if (place.choice === undefined) {
      // Starting at once, as pressed: the runtime's launch takes over when it lands, and a start that never lands lets go.
      const key = attemptKey(place, runnableId)
      const mine = launches.filter(
        (launch) => launch.runnableId === runnableId && runsAt(launch, place, runnables.find((one) => one.id === runnableId)?.repository),
      )
      if (live(runnableId) !== undefined) return
      const token = ++pressed.current
      attempt(key, { state: 'starting', seen: mine.map((launch) => launch.id), token, runnableId, place })
      holdStart(key, token, onRun(runnableId, place.kind === 'task' ? place.key.slice('task:'.length) : null))
      return
    }
    if (onRunRef === undefined) return
    const key = attemptKey(place, runnableId)
    attempt(key, { state: 'fetching' })
    onRunRef(runnableId, refOf(place.choice)).then(
      () => attempt(key, null),
      (failure: unknown) => attempt(key, { state: 'unfetched', why: messageOf(failure), at: new Date().toISOString() }),
    )
  }

  // On the project: the default branch, the tasks, the place picked, and every pull request or branch something runs or failed on.
  const places = (() => {
    if (taskId !== null) return []
    const all: RunPlace[] = [main, ...(tasks ?? []).map((task): RunPlace => ({ key: `task:${task.id}`, kind: 'task', label: task.title }))]
    const add = (one: RunPlace) => {
      if (!all.some((known) => known.key === one.key || sameRef(known, one))) all.push(one)
    }
    if (place.kind !== 'main') add(place)
    for (const launch of launches)
      add(placeOfLaunch(launch, several ? runnables.find((one) => one.id === launch.runnableId)?.repository : undefined))
    return all.map((one) => saidAt(one, runnables, launches, attempts, several))
  })()

  return (
    <>
      {taskId === null && (
        <PlaceSwitcher
          projectId={projectId}
          current={place}
          places={places}
          onPick={pickOrMove}
          onCreate={create}
          createFrom={defaults.length === 1 ? defaults[0] : undefined}
          repositories={
            several
              ? shown?.map((one): RunRepository => ({
                  name: one.name,
                  defaultBranch: one.defaultBranch ?? MAIN.label,
                  branch: branchOf(one),
                }))
              : undefined
          }
          about={about}
          onConnect={onConnect}
        />
      )}
      <RunButton
        targets={targetsOf(runnables, launches, place, now, attempts)}
        onRun={run}
        onStop={(id) => {
          const launch = live(id)
          if (launch !== undefined) onStop(launch.id)
        }}
        onOpen={(id) => {
          const launch = live(id)
          // Beside the conversation on screen, where it has one; else in the person's browser.
          if (launch?.url != null) opener.run(launch.url, runOpenedOf(launch))
        }}
        onClear={(id) => {
          const key = attemptKey(place, id)
          if (attempts.has(key)) attempt(key, null)
          else {
            const launch = ended(id)
            if (launch !== undefined) onClear(launch.id)
          }
        }}
        // Asking needs no dialog: it goes straight to the coordinator's composer.
        onAdd={(way) => (way === 'ask' ? dialogs.ask() : dialogs.show({ kind: 'add', way }))}
        onEdit={() => dialogs.show({ kind: 'list' })}
        // In the task's worktree on a task, the project's repository on the project, as Ctrl+` opens one.
        onTerminal={() =>
          footStoreOf(client, feed, host, projectId).openTerminal({
            taskId,
            where: (taskId === null ? shown?.[0]?.name : tasks?.find((one) => one.id === taskId)?.title) ?? project,
          })
        }
      />
      <RunDialogs projectId={projectId} project={project} runnables={runnables} dialogs={dialogs} afterEdit={{ kind: 'list' }} />
    </>
  )
}
