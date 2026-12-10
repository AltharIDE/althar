import { useState } from 'react'

import type { KeptSetup, ProjectRepository } from '@althar/contracts'
import { IconButton } from '@althar/ui/primitives'
import { RepositorySetups } from '@althar/ui/setup'

import { listedOf, RunDialogs, useRunDialogs } from '../../../../src/renderer/features/runs/Runs'
import { useSetups } from '../../../../src/renderer/features/projectSettings/useSetups'
import { shortFolder } from '../../../../src/renderer/shared/words/folders'
import { useLook } from '../../state'
import { Code, Item, List, Quiet, Row, Rows, Section } from '../../system/Page'
import type { BodyProps } from './ProjectBody'
import r from './running.module.css'

/*
 * Running: what Run starts, a list in the person's order, the first what Run starts; each changed, made first or taken
 * out on hover. Then each repository's setup and teardown, a row each that opens to its commands, flat, and is edited
 * in the kit's editor only when asked. Where tasks' folders are isn't said here again: it is General's, and where
 * new tasks start is Tasks'. In B a repository's setup sits with the repository, in Code and issues, and this page
 * says so in one row.
 */

const SHOWN = 6
const FROM = { repository: 'worked out', person: 'yours', coordinator: 'the coordinator’s', agent: 'an agent’s' } as const

type Repository = Pick<ProjectRepository, 'id' | 'name' | 'path' | 'setup'>

/** A setup in a few words: what it runs and copies, and whether anything is undone. */
export const setupLine = (setup: KeptSetup | null): string => {
  if (setup === null || (setup.commands.length === 0 && setup.copy.length === 0 && (setup.teardown ?? []).length === 0))
    return 'Nothing to set up'
  const said = [
    setup.commands.length === 0 ? null : setup.commands.length === 1 ? setup.commands[0] : `${setup.commands.length} commands`,
    setup.copy.length === 0 ? null : `${setup.copy.length} ${setup.copy.length === 1 ? 'file' : 'files'} copied`,
    (setup.teardown ?? []).length === 0 ? null : 'undone as it goes',
  ].filter((one) => one !== null)
  return said.join(' · ')
}

/** A repository's setup, opened: its commands, what it copies and its teardown, flat; edited in the kit's editor. */
export function SetupOpen({
  repository,
  setup,
  onChange,
  onClear,
  failed,
}: {
  repository: Repository
  setup: KeptSetup | null
  onChange: (id: string, setup: KeptSetup | null) => void
  onClear: (id: string) => void
  failed: string | null
}) {
  const [editing, setEditing] = useState(false)
  if (editing)
    return (
      <div className={r.edit}>
        <RepositorySetups
          repositories={[
            { id: repository.id, name: repository.name, checkout: repository.path === null ? null : shortFolder(repository.path), setup },
          ]}
          onChange={onChange as never}
          onClear={onClear}
          error={failed ?? undefined}
        />
        <Quiet onClick={() => setEditing(false)}>Done</Quiet>
      </div>
    )
  return (
    <div className={r.open}>
      <Code label="Setup" lines={setup?.commands ?? []} empty="No commands" />
      {(setup?.copy ?? []).length > 0 && <Code label="Copied from your checkout" lines={setup?.copy ?? []} files />}
      <Code label="Teardown, as its folder goes" lines={setup?.teardown ?? []} empty="Nothing to undo" />
      <span className={r.foot}>
        {setup?.by === 'agent' ? 'Recorded by an agent as it set a task up' : 'Set by you'}
        <Quiet onClick={() => setEditing(true)} icon="pencil">
          Edit
        </Quiet>
      </span>
    </div>
  )
}

export function Running({ projectId, model, runnables, repositories, onSection }: BodyProps) {
  const look = useLook()
  const dialogs = useRunDialogs(projectId, runnables)
  const setups = useSetups(projectId)
  const [all, setAll] = useState(false)
  const [chosen, setChosen] = useState<string | null>(null)
  const { runs } = dialogs
  const kept = runs.shown ?? []
  const ids = kept.map((one) => one.id)
  const shown = all ? kept : kept.slice(0, SHOWN)
  const repos = repositories ?? []
  const several = new Set(kept.map((one) => one.repository)).size > 1
  return (
    <>
      <Section
        title="What Run starts"
        tip="Run starts the first; the rest are in its list. An agent runs the first unless it’s told otherwise. What a repository says it runs is worked out; what you, the coordinator or an agent kept is theirs."
        action={
          <Quiet icon="plus" onClick={() => dialogs.show({ kind: 'add', way: 'type' })}>
            Add
          </Quiet>
        }
      >
        <List>
          {shown.map((one, i) => {
            const listed = listedOf(one)
            return (
              <Item
                key={one.id}
                icon={i === 0 ? 'play' : 'terminal'}
                name={
                  <span className={r.runName}>
                    {listed.name ?? <code className={r.command}>{listed.command}</code>}
                    {i === 0 && <span className={r.first}>Run</span>}
                  </span>
                }
                {...(listed.name === undefined ? {} : { detail: listed.command, mono: true })}
                aside={several ? one.repository : FROM[one.from]}
                actions={
                  <>
                    {i > 0 && (
                      <IconButton
                        icon="up"
                        size="small"
                        label="Make it what Run starts"
                        onClick={() => void runs.order([one.id, ...ids.filter((id) => id !== one.id)])}
                      />
                    )}
                    <IconButton icon="pencil" size="small" label="Change" onClick={() => dialogs.show({ kind: 'edit', id: one.id })} />
                    <IconButton icon="close" size="small" label="Take out" onClick={() => runs.drop(one.id)} />
                  </>
                }
              />
            )
          })}
        </List>
        {kept.length > SHOWN && <Quiet onClick={() => setAll(!all)}>{all ? 'Fewer' : `All ${kept.length}`}</Quiet>}
      </Section>
      {repos.length > 0 &&
        (look === 'b' ? (
          <Section title="Setup and teardown">
            <Rows>
              <Row
                name="With each repository"
                tip="How a task’s copy of each repository is made ready, and what is undone as its folder goes. New tasks use what’s there; folders already made keep theirs."
                line={setupsLine(repos.map((one) => setups.shown(one.id, one.setup)))}
                control={<Quiet onClick={() => onSection('code')}>Code and issues</Quiet>}
              />
            </Rows>
          </Section>
        ) : (
          <Section
            title="Setup and teardown"
            tip="How a task’s copy of each repository is made ready before its lead starts, and what is undone as its folder goes. New tasks use what’s here; folders already made keep theirs. An agent may record a setup as it finds one, and asks before replacing yours."
          >
            <List>
              {repos.map((one) => {
                const setup = setups.shown(one.id, one.setup)
                const opened = chosen === one.id
                return (
                  <Item
                    key={one.id}
                    icon="folder"
                    name={one.name}
                    detail={setupLine(setup)}
                    {...(setup?.by === 'agent' ? { aside: 'By an agent' } : {})}
                    opened={opened}
                    onOpen={() => setChosen(opened ? null : one.id)}
                    open={
                      <SetupOpen
                        repository={one}
                        setup={setup}
                        onChange={setups.change as never}
                        onClear={(id) => setups.change(id, null)}
                        failed={setups.failed}
                      />
                    }
                  />
                )
              })}
            </List>
          </Section>
        ))}
      <RunDialogs projectId={projectId} project={model.name ?? ''} runnables={kept} dialogs={dialogs} afterEdit={null} />
    </>
  )
}

const setupsLine = (setups: ReadonlyArray<KeptSetup | null>) => {
  const set = setups.filter((one) => one !== null && one.commands.length > 0).length
  return set === 0 ? 'None set up yet' : `${set} of ${setups.length} set up`
}
