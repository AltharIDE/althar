import { useEffect, useRef, useState } from 'react'

import type { KeptSetup, ProjectRepository, Runnable, WorksIn } from '@althar/contracts'
import { Icon } from '@althar/ui/foundations'
import { Button, Code, IconButton, Problem } from '@althar/ui/primitives'
import { SettingDrill, SettingGroup, SettingItem, SettingItems, SettingList, SettingRow, SetupTimeline } from '@althar/ui/setup'

import { shortFolder } from '../../shared/words/folders'
import { RunDialogs, useRunDialogs } from '../runs/Runs'
import s from './ProjectSettings.module.css'
import r from './RunningSection.module.css'
import { HEADING } from './sections'
import { useSetups } from './useSetups'

/*
 * What a project runs with no agent (ADR-044), in the person's order: the first is what Run starts and what an agent
 * runs by default. Each is made what Run starts, moved up, changed or taken out on hover, and more are added in the
 * same dialogs as from Run. A long list shows its first few until all are asked for. Then how each new task's folder
 * of each repository gets ready before its lead starts, and what is undone as it goes (ADR-080): a module each, with
 * its setup in a line, that opens in place of the page into a task's folder through its life, each line changed where
 * it is. Then where its tasks' work goes: their worktrees on this computer, or the person's own checkout, changed in
 * the project's Tasks, where new tasks are said to start.
 */

/** How many of what it runs show until all are asked for. */
export const SHOWN = 6

export const text = {
  runs: 'What Run starts',
  runsNote:
    'Run starts the first; the rest are in its list. An agent runs the first unless it’s told otherwise. What a repository says it runs is worked out; what you, the coordinator or an agent kept is theirs.',
  add: 'Add',
  first: 'Run',
  makeFirst: (label: string) => `Make ${label} what Run starts`,
  up: (label: string) => `Move ${label} up`,
  edit: (label: string) => `Change ${label}`,
  remove: (label: string) => `Take out ${label}`,
  all: (n: number) => `All ${n}`,
  fewer: 'Fewer',
  empty: 'Nothing to run yet',
  emptyLine: 'Add what you start by hand, such as a dev server, and Run starts it with no agent.',
  from: { repository: 'worked out', person: 'yours', coordinator: 'the coordinator’s', agent: 'an agent’s' } satisfies Record<
    Runnable['from'],
    string
  >,
  setups: 'Setup and teardown',
  setupsNote:
    'How a task’s copy of each repository is made ready before its lead starts, and what is undone as its folder goes. New tasks use what’s here; folders already made keep theirs. An agent may record a setup as it finds one, and asks before replacing yours.',
  byAgent: 'By an agent',
  back: 'Running',
  where: 'Where its work goes',
  worktrees: 'Worktrees',
  worktreesUnmade: 'Made with its first task',
  checkout: 'Your own checkout',
  checkoutNote: 'New tasks start in it, one at a time, beside your own edits.',
  change: 'Change',
}

/** A setup in a few words: what it runs and copies, and whether anything is undone as its folder goes. */
export const setupLine = (setup: KeptSetup | null): string => {
  const teardown = setup?.teardown ?? []
  if (setup === null || (setup.commands.length === 0 && setup.copy.length === 0 && teardown.length === 0)) return 'Nothing to set up'
  return [
    setup.commands.length === 0 ? null : setup.commands.length === 1 ? setup.commands[0] : `${setup.commands.length} commands`,
    setup.copy.length === 0 ? null : `${setup.copy.length} ${setup.copy.length === 1 ? 'file' : 'files'} copied`,
    teardown.length === 0 ? null : 'undone as it goes',
  ]
    .filter((one) => one !== null)
    .join(' · ')
}

/** The ids, the one at `from` moved to `to`. */
const moved = (ids: ReadonlyArray<string>, from: number, to: number) => {
  const rest = ids.filter((_, at) => at !== from)
  return [...rest.slice(0, to), ...ids.slice(from, from + 1), ...rest.slice(to)]
}

export function RunningSection({
  projectId,
  project,
  runnables,
  repositories,
  worktrees,
  worksIn = 'worktree',
  onWorksIn,
}: {
  projectId: string
  /** The project's name, for the list's title. */
  project: string
  /** What it runs, in its order; null until its coordinator is read. */
  runnables: ReadonlyArray<Runnable> | null
  /** Its repositories, each with its host and whether Althar is signed in there, and its setup; null until they are read. */
  repositories: ReadonlyArray<Pick<ProjectRepository, 'id' | 'name' | 'path' | 'host' | 'setup'>> | null
  /** Where its tasks' worktrees are; null before it has had a task. */
  worktrees: string | null
  /** Where its new tasks start: a worktree each, or the person's checkout. */
  worksIn?: WorksIn
  /** Goes to where that is set: its Tasks. */
  onWorksIn: () => void
}) {
  const dialogs = useRunDialogs(projectId, runnables)
  const setups = useSetups(projectId)
  const [opened, setOpened] = useState<string | null>(null)
  const [all, setAll] = useState(false)
  const { runs } = dialogs
  // As the person left it: one taken out gone at once.
  const kept = runs.shown ?? []
  // The order it was put in shows at once, and only the latest order's answer settles it. Refused, what is kept shows
  // again. Kept, it shows until what it runs is read after that answer: the runtime sends a read after the write it
  // follows on the one connection, so the first read past the answer has it. Never by a read that only happens to match,
  // which may be one from before, nor by an earlier order's answer while a later one is under way.
  const [put, setPut] = useState<{
    readonly at: number
    readonly ids: ReadonlyArray<string>
    /** Once its answer says it is kept: the read as it stood then, to wait past. */
    readonly keptWith?: ReadonlyArray<Runnable> | null
  } | null>(null)
  const puts = useRef(0)
  // The read as it stands, for an answer that comes later.
  const read = useRef(runnables)
  useEffect(() => {
    read.current = runnables
  }, [runnables])
  if (put?.keptWith !== undefined && runnables !== put.keptWith) setPut(null)
  const ordered =
    put === null
      ? kept
      : [...put.ids.flatMap((id) => kept.filter((one) => one.id === id)), ...kept.filter((one) => !put.ids.includes(one.id))]
  const ids = ordered.map((one) => one.id)
  const order = (next: ReadonlyArray<string>) => {
    const at = ++puts.current
    setPut({ at, ids: next })
    void runs.order(next).then((kept) => {
      setPut((now) => (now?.at !== at ? now : kept ? { ...now, keptWith: read.current } : null))
    })
  }
  const shown = all ? ordered : ordered.slice(0, SHOWN)
  const several = new Set(kept.map((one) => one.repository)).size > 1
  const runDialogs = <RunDialogs projectId={projectId} project={project} runnables={kept} dialogs={dialogs} afterEdit={null} />

  // A repository's setup, opened in place of the page.
  const drilled = repositories?.find((one) => one.id === opened)
  if (drilled !== undefined)
    return (
      <>
        <SettingDrill title={drilled.name} back={text.back} aside={text.setups} onBack={() => setOpened(null)} headingLevel={HEADING.part}>
          <SetupTimeline
            setup={setups.shown(drilled.id, drilled.setup)}
            onChange={(next) => setups.change(drilled.id, next)}
            onClear={() => setups.change(drilled.id, null)}
            error={setups.failed ?? undefined}
          />
        </SettingDrill>
        {runDialogs}
      </>
    )

  return (
    <>
      <SettingGroup
        title={text.runs}
        headingLevel={HEADING.part}
        note={text.runsNote}
        action={
          <Button variant="quiet" size="small" icon="plus" onClick={() => dialogs.show({ kind: 'add', way: 'type' })}>
            {text.add}
          </Button>
        }
      >
        {runs.shown !== null &&
          (ordered.length === 0 ? (
            <SettingItems>
              <SettingItem icon="play" name={text.empty} detail={text.emptyLine} />
            </SettingItems>
          ) : (
            <SettingItems label={text.runs}>
              {shown.map((one, at) => {
                const label = one.name ?? one.command
                return (
                  <SettingItem
                    key={one.id}
                    icon={at === 0 ? 'play' : 'terminal'}
                    name={
                      <span className={r.runName}>
                        <span className={r.runWords}>{one.name ?? <code className={r.command}>{one.command}</code>}</span>
                        {at === 0 && <span className={r.first}>{text.first}</span>}
                      </span>
                    }
                    {...(one.name === null ? {} : { detail: one.command, mono: true })}
                    aside={several ? one.repository : text.from[one.from]}
                    actions={
                      <>
                        {at > 1 && (
                          <IconButton icon="up" size="small" label={text.up(label)} onClick={() => order(moved(ids, at, at - 1))} />
                        )}
                        {at > 0 && (
                          <IconButton
                            icon="play"
                            size="small"
                            label={text.makeFirst(label)}
                            onClick={() => order([one.id, ...ids.filter((id) => id !== one.id)])}
                          />
                        )}
                        <IconButton
                          icon="pencil"
                          size="small"
                          label={text.edit(label)}
                          onClick={() => dialogs.show({ kind: 'edit', id: one.id })}
                        />
                        <IconButton icon="close" size="small" label={text.remove(label)} onClick={() => runs.drop(one.id)} />
                      </>
                    }
                  />
                )
              })}
            </SettingItems>
          ))}
        {ordered.length > SHOWN && (
          <Button variant="quiet" size="small" className={r.more} aria-expanded={all} onClick={() => setAll(!all)}>
            {all ? text.fewer : text.all(ordered.length)}
          </Button>
        )}
        {/* What went wrong in a dialog is said in it; here, only what went wrong in the list. */}
        {dialogs.showing === null && runs.error !== null && <Problem>{runs.error}</Problem>}
      </SettingGroup>
      {repositories !== null && repositories.length > 0 && (
        <SettingGroup title={text.setups} headingLevel={HEADING.part} note={text.setupsNote}>
          <SettingItems label={text.setups}>
            {repositories.map((repository) => {
              const setup = setups.shown(repository.id, repository.setup)
              return (
                <SettingItem
                  key={repository.id}
                  icon="folder"
                  name={repository.name}
                  detail={setupLine(setup)}
                  {...(setup?.by === 'agent' ? { aside: text.byAgent } : {})}
                  onOpen={() => setOpened(repository.id)}
                />
              )
            })}
          </SettingItems>
        </SettingGroup>
      )}
      <SettingGroup title={text.where} headingLevel={HEADING.part}>
        <SettingList>
          <SettingRow
            title={worksIn === 'checkout' ? text.checkout : text.worktrees}
            note={
              worksIn === 'checkout' ? (
                text.checkoutNote
              ) : worktrees === null ? (
                text.worktreesUnmade
              ) : (
                <Code className={s.code}>{shortFolder(worktrees)}</Code>
              )
            }
            mark={<Icon name="folder" size={15} className={s.glyph} />}
          >
            {({ labelledBy }) => (
              <Button size="small" aria-describedby={labelledBy} onClick={onWorksIn}>
                {text.change}
              </Button>
            )}
          </SettingRow>
        </SettingList>
      </SettingGroup>
      {runDialogs}
    </>
  )
}
