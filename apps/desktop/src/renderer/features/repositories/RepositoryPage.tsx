import { useState } from 'react'

import type { ConnectionList, ProjectRepository, RepositoryHost, Service } from '@althar/contracts'
import { BrandMark, HostReach } from '@althar/ui/foundations'
import { BranchSelect, Button, type HeadingLevel, Menu, MenuItem, Problem, Select } from '@althar/ui/primitives'
import { SettingDrill, SettingList, SettingRow } from '@althar/ui/setup'

import { canCall } from '../../data/client'
import { useServices } from '../../data/Services'
import type { WorkTowardModel } from '../../shared/repositories/useWorkToward'
import { hostChoices, PutOnHost, thingOn } from '../../shared/cards/PutOnHost'
import { shortFolder } from '../../shared/words/folders'
import { productBrand } from '../../shared/words/products'
import { serviceOfProduct } from '../connections/ways'
import { openingOfHost, reachOf } from './Repositories'
import s from './RepositoryPage.module.css'
import type { RepositoriesModel } from './useRepositories'

/*
 * A repository's own page, opened from its module on the map in place of Code and issues: where it is here, where its
 * work goes and, for a fork, the repository it forks and where its pull requests open; the branch its new tasks work
 * toward; and, never for the last, leaving it out. One whose work stays here is put on a code host from here, through
 * the form a finished task's card uses. Each change is kept at once, and one that didn't hold says why where it was made.
 */

export const text = {
  here: (place: string) => `On ${place}`,
  notHere: (place: string) => `Not on ${place}`,
  goesTo: 'Its work goes to',
  stays: (place: string) => `Stays on ${place}`,
  open: (host: string) => `Open on ${host}`,
  connect: (host: string) => `Connect ${host}`,
  signInAgain: (host: string) => `Sign in to ${host} again`,
  /** Who opens its pull requests, where Althar can't. */
  what: {
    [HostReach.NotConnected]: 'You open its pull requests until Althar is connected there.',
    [HostReach.SignInAgain]: 'You open its pull requests until you sign in again.',
    [HostReach.Unknown]: 'You open its pull requests: Althar doesn’t connect to this host.',
  },
  pushTo: 'Push to…',
  putOn: (name: string) => `Put ${name} on a host`,
  newOn: (thing: string, host: string) => `A new ${thing} on ${host}`,
  connectFor: (host: string) => `Connect ${host}…`,
  forks: 'It forks',
  /** The repository it forks, where its clone calls it something other than upstream. */
  calledAs: (remote: string) => `Your clone calls it ${remote}`,
  noRemote: 'Your clone has no remote for it',
  addRemote: 'Add remote',
  target: 'Pull requests open on',
  targetLabel: (name: string) => `Where ${name}’s pull requests open`,
  upstreamBranches: (upstream: string) => `${upstream}, branches too`,
  noPush: (upstream: string) => `You can’t push to ${upstream} yet. Its owners can give you access.`,
  toward: 'Work toward',
  towardLabel: (name: string) => `Work toward in ${name}`,
  towardNote: 'New tasks start from this branch and open their pull requests into it. Tasks already made keep theirs.',
  leaveOut: (name: string) => `Leave ${name} out of the project`,
  keeps: (tasks: number) => (tasks === 1 ? 'The task using it keeps it' : `The ${tasks} tasks using it keep it`),
}

/** A path on a code host, by the host's mark. */
function Remote({ host, path }: { host: RepositoryHost; path: string }) {
  return (
    <span className={s.remote}>
      {host.product !== null && <BrandMark brand={productBrand(host.product)} size={13} />}
      <code className={s.path}>{path}</code>
    </span>
  )
}

export function RepositoryPage({
  repository,
  model,
  toward,
  connections,
  onConnect,
  place,
  back,
  headingLevel,
  onBack,
}: {
  repository: ProjectRepository
  model: RepositoriesModel
  /** The branch new tasks work toward, as the person changes it. */
  toward: WorkTowardModel
  /** The code hosts connected, for what putting it on one offers. */
  connections: ConnectionList | null
  /** Connects its host, or another to put it on, over the page. */
  onConnect: (opening: ReturnType<typeof openingOfHost>) => void
  /** Where it is: This Mac, or the home a window on another computer is on. */
  place: string
  /** The page the way back goes to, by its name, and the page's heading's rank. */
  back: string
  headingLevel: HeadingLevel
  onBack: () => void
}) {
  const { client } = useServices()
  // Put on a host only where this window may: an older home doesn't let a window on another computer.
  const publishes = canCall(client, 'ListRepositoryOwners') && canCall(client, 'PublishRepository')
  // The connection it is being put on, once one is chosen.
  const [putting, setPutting] = useState<string | null>(null)
  const { host, fork } = repository
  const reach = host === null ? null : reachOf(host)
  const href = host?.url ?? null
  // A fork's branches go to the repository it forks where the person said so and its host hasn't since said they can't.
  const upstreamBranches = fork !== null && fork.target === 'upstream_branch' && fork.canPush !== false
  const defaultBranch = repository.defaultBranch ?? 'main'
  const branch = toward.shown(repository.id, repository.workToward ?? null) ?? defaultBranch
  const failed = toward.failed?.repositoryId === repository.id ? toward.failed.message : null
  const last = (model.repositories?.length ?? 0) <= 1
  const choices = hostChoices(connections)
  const connection = choices.ready.find((one) => one.id === putting)
  return (
    <SettingDrill title={repository.name} back={back} onBack={onBack} headingLevel={headingLevel}>
      {model.error !== null && <Problem>{model.error}</Problem>}
      <SettingList>
        <SettingRow
          title={repository.path === null ? text.notHere(place) : text.here(place)}
          {...(repository.path === null ? {} : { note: <code className={s.path}>{shortFolder(repository.path)}</code> })}
        >
          {() => null}
        </SettingRow>
        <SettingRow
          title={text.goesTo}
          note={host === null ? text.stays(place) : <Remote host={host} path={upstreamBranches ? fork.upstream : host.path} />}
          {...(reach === null || reach === HostReach.Connected ? {} : { more: text.what[reach] })}
          {...(host !== null || connection === undefined
            ? {}
            : {
                under: (
                  <PutOnHost
                    projectId={model.projectId ?? ''}
                    repository={repository.id}
                    name={repository.name}
                    branch={repository.branch ?? defaultBranch}
                    connection={{
                      id: connection.id,
                      name: connection.name,
                      product: connection.product,
                      thing: thingOn(serviceOfProduct(connection.product)),
                    }}
                    onDone={() => setPutting(null)}
                    onBack={() => setPutting(null)}
                  />
                ),
              })}
        >
          {() => (
            <>
              {host !== null && (reach === HostReach.NotConnected || reach === HostReach.SignInAgain) && (
                <Button
                  size="small"
                  variant={reach === HostReach.SignInAgain ? 'signal' : 'default'}
                  onClick={() => onConnect(openingOfHost(connections, host))}
                >
                  {reach === HostReach.SignInAgain ? text.signInAgain(host.name) : text.connect(host.name)}
                </Button>
              )}
              {href !== null && host !== null && (
                // The window opens web pages in the person's browser.
                <Button variant="quiet" size="small" icon="external" onClick={() => void window.open(href, '_blank')}>
                  {text.open(host.name)}
                </Button>
              )}
              {host === null && publishes && model.projectId !== null && (
                <Menu
                  label={text.putOn(repository.name)}
                  align="end"
                  trigger={
                    <Button variant="quiet" size="small" trailingIcon="chevronD">
                      {text.pushTo}
                    </Button>
                  }
                >
                  {choices.hosts.map((one) => (
                    <MenuItem
                      key={one.id}
                      lead={<BrandMark brand={one.brand} size={14} />}
                      // A host not connected yet connects first, over the page; then it's offered as the others are.
                      onSelect={() => (one.connected ? setPutting(one.id) : onConnect({ service: one.id as Service }))}
                    >
                      {one.connected ? text.newOn(one.thing, one.name) : text.connectFor(one.name)}
                    </MenuItem>
                  ))}
                </Menu>
              )}
            </>
          )}
        </SettingRow>
        {host !== null && fork !== null && (
          <>
            <SettingRow
              title={text.forks}
              note={
                fork.remote === null ? (
                  text.noRemote
                ) : (
                  <>
                    <code className={s.path}>{fork.upstream}</code>
                    {fork.remote !== 'upstream' && <> · {text.calledAs(fork.remote)}</>}
                  </>
                )
              }
            >
              {() =>
                fork.remote === null ? (
                  <Button size="small" onClick={() => void model.addParentRemote(repository.id)}>
                    {text.addRemote}
                  </Button>
                ) : null
              }
            </SettingRow>
            <SettingRow title={text.target} {...(fork.canPush === false ? { note: text.noPush(fork.upstream) } : {})}>
              {() => (
                <Select
                  label={text.targetLabel(repository.name)}
                  variant="quiet"
                  options={[
                    { value: 'upstream' as const, label: fork.upstream },
                    { value: 'fork' as const, label: host.path },
                    // Offered where its host says the person can push there; chosen before and no longer so, it shows what was chosen.
                    ...(fork.canPush === true || fork.target === 'upstream_branch'
                      ? [{ value: 'upstream_branch' as const, label: text.upstreamBranches(fork.upstream) }]
                      : []),
                  ]}
                  value={fork.target}
                  onChange={(target) => model.setTarget(repository.id, target)}
                />
              )}
            </SettingRow>
          </>
        )}
        <SettingRow
          title={text.toward}
          more={text.towardNote}
          {...(failed === null ? {} : { under: <Problem size="small">{failed}</Problem> })}
        >
          {() => (
            <BranchSelect
              label={text.towardLabel(repository.name)}
              variant="quiet"
              value={branch}
              branches={repository.branches ?? [defaultBranch]}
              defaultBranch={defaultBranch}
              onChange={(next) => toward.change(repository.id, next === defaultBranch ? null : next)}
              onCreate={(name) => toward.create(repository.id, name)}
              note={text.towardNote}
            />
          )}
        </SettingRow>
      </SettingList>
      {!last && (
        <div className={s.leave}>
          <Button
            variant="quiet"
            size="small"
            className={s.leaveButton}
            onClick={() => {
              void model.leaveOut(repository.id)
              onBack()
            }}
          >
            {text.leaveOut(repository.name)}
          </Button>
          {repository.tasks > 0 && <span className={s.keeps}>{text.keeps(repository.tasks)}</span>}
        </div>
      )}
    </SettingDrill>
  )
}
