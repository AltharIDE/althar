import { useState } from 'react'

import type { ConnectionList, ProjectRepository, RepositoryHost, Service } from '@althar/contracts'
import { ChangeTarget, HostReach } from '@althar/ui/foundations'
import { Problem } from '@althar/ui/primitives'
import { type MapHost, type MapRepository } from '@althar/ui/setup'
import { ProjectRepositories } from '@althar/ui/screens'

import { device } from '../../shared/words/device'
import { shortFolder } from '../../shared/words/folders'
import { PartPending, pendingText } from '../../shared/window/Pending'
import { useWorkToward, type WorkTowardModel } from '../../shared/repositories/useWorkToward'
import { productBrand } from '../../shared/words/products'
import { hostChoices, PutOnHost, thingOn } from '../../shared/cards/PutOnHost'
import { serviceOfProduct } from '../connections/ways'
import { type Opening, openingFor } from '../connections/ConnectDialog'
import { canCall } from '../../data/client'
import { useServices } from '../../data/Services'
import { useWorkspaceName } from '../workspaces/useWorkspaces'
import { HEADING } from '../projectSettings/sections'
import { CloneInto } from './CloneInto'
import s from './Repositories.module.css'
import type { RepositoriesModel } from './useRepositories'

/*
 * A project's repositories, in its settings: where each is on this computer
 * and where its work goes, the branch its new tasks work toward, and for a
 * fork, where its pull requests open. The kit's part; a folder is added through the system's picker or
 * dropped on it, or a repository cloned into it, chosen as a new project's
 * is, and a host its work goes to is connected over the page, as the
 * section connects a tracker.
 */

/** Where a clone is, said of the workspace a window on another computer is on: on runner-1, not this Mac. */
const placedOn = (home: string) => ({
  here: `On ${home}`,
  elsewhere: `Not on ${home}`,
  stays: `Stays on ${home}`,
  staysHere: `Its work stays on ${home}.`,
})

export const text = {
  /** The project, where its name isn't known. */
  project: 'The project',
  /** The kit's words for this computer. */
  map: {
    here: `On ${device.this}`,
    elsewhere: `Not on ${device.this}`,
    stays: `Stays on ${device.this}`,
    staysHere: `Its work stays on ${device.this}.`,
  },
}

const TARGETS = { upstream: ChangeTarget.Upstream, fork: ChangeTarget.Fork, upstream_branch: ChangeTarget.UpstreamBranch } as const

/** A host by what its repositories share: the code host and its instance, or, for one Althar doesn't know, its address. */
const hostId = (host: RepositoryHost) => `${host.product ?? 'elsewhere'}:${host.instance ?? host.name}`

/** Whether Althar reaches the host, as the person's sign-in there stands. */
const reachOf = (host: RepositoryHost): HostReach =>
  host.product === null
    ? HostReach.Unknown
    : host.account === null
      ? HostReach.NotConnected
      : host.account.state === 'ready'
        ? HostReach.Connected
        : HostReach.SignInAgain

/**
 * A repository as the kit's map draws it; with `toward`, the branch its new
 * tasks work toward, as the person changes it, for every repository, as Work
 * toward in the Tasks section offers it, a remote or none.
 */
export const entryOf = (repository: ProjectRepository, toward?: WorkTowardModel['shown']): MapRepository => ({
  id: repository.id,
  name: repository.name,
  ...(repository.path === null
    ? {}
    : { where: shortFolder(repository.folder === null ? repository.path : `${repository.path}/${repository.folder}`) }),
  ...(repository.branch === null ? {} : { branch: repository.branch }),
  ...(toward === undefined ? {} : { toward: towardOf(repository, toward) }),
  tasks: repository.tasks,
  ...(repository.host === null
    ? {}
    : {
        remote: {
          host: hostId(repository.host),
          path: repository.host.path,
          ...(repository.host.url === null ? {} : { href: repository.host.url }),
        },
        ...(repository.fork === null
          ? {}
          : {
              fork: {
                upstream: repository.fork.upstream,
                target: TARGETS[repository.fork.target],
                ...(repository.fork.canPush === null ? {} : { canPush: repository.fork.canPush }),
                remote: repository.fork.remote,
              },
            }),
      }),
})

/** The branch a repository's new tasks work toward, its default unless the person chose another, among those it has. */
const towardOf = (repository: ProjectRepository, shown: WorkTowardModel['shown']) => {
  const defaultBranch = repository.defaultBranch ?? 'main'
  return {
    branch: shown(repository.id, repository.workToward ?? null) ?? defaultBranch,
    defaultBranch,
    branches: repository.branches ?? [defaultBranch],
  }
}

/** The hosts the repositories' work goes to, each once, in the order their repositories come. */
export const hostsOf = (repositories: ReadonlyArray<ProjectRepository>): MapHost[] =>
  repositories.flatMap((repository, index) => {
    const host = repository.host
    if (host === null) return []
    const id = hostId(host)
    if (repositories.slice(0, index).some((before) => before.host !== null && hostId(before.host) === id)) return []
    return [
      {
        id,
        name: host.name,
        ...(host.product === null ? {} : { brand: productBrand(host.product) }),
        ...(host.instance === null ? {} : { instance: host.instance }),
        reach: reachOf(host),
        ...(host.account === null ? {} : { account: host.account.login }),
      },
    ]
  })

export function Repositories({
  model,
  connections,
  onConnect,
}: {
  model: RepositoriesModel
  /** The code hosts and trackers connected, for what connecting a host opens on. */
  connections: ConnectionList | null
  /** Connects a host the work goes to, over the page: its walk in, or all of them where it is connected. */
  onConnect: (opening: Opening) => void
}) {
  const { client } = useServices()
  const where = useWorkspaceName()
  // Put on a host only where this window may: an older workspace doesn't let a window on another computer.
  const publishes = canCall(client, 'ListRepositoryOwners') && canCall(client, 'PublishRepository')
  // A repository only on this computer being put on a host: which, and through which connection.
  const [putting, setPutting] = useState<{ readonly repository: string; readonly connection: string } | null>(null)
  // A repository being chosen to clone into it.
  const [cloning, setCloning] = useState(false)
  const toward = useWorkToward(model.projectId ?? '')
  const repositories = model.repositories
  if (repositories === null)
    return model.error === null ? <PartPending label={pendingText.page} /> : <Problem className={s.error}>{model.error}</Problem>
  return (
    <ProjectRepositories
      project={model.project ?? text.project}
      repositories={repositories.map((repository) => entryOf(repository, model.projectId === null ? undefined : toward.shown))}
      hosts={hostsOf(repositories)}
      reading={model.reading}
      {...(model.worktrees === null ? {} : { worktrees: model.worktrees })}
      adding={model.adding}
      onTowardChange={toward.change}
      onTowardCreate={toward.create}
      onTargetChange={model.setTarget}
      onAddRemote={(id) => void model.addParentRemote(id)}
      onLeaveOut={(id) => void model.leaveOut(id)}
      onAdd={() => void model.add()}
      onDrop={(files) => void model.addDropped(files)}
      onClone={() => setCloning((now) => !now)}
      cloning={cloning ? <CloneInto model={model} list={connections} have={repositories} onDone={() => setCloning(false)} /> : null}
      // The window opens web pages in the person's browser.
      onOpen={(href) => void window.open(href, '_blank')}
      onConnect={(id) => {
        const host = repositories
          .flatMap((repository) => (repository.host === null ? [] : [repository.host]))
          .find((one) => hostId(one) === id)
        const product = host?.product ?? null
        onConnect(host === undefined || product === null ? 'all' : openingFor(connections, product, host.instance))
      }}
      {...(model.projectId === null || !publishes
        ? {}
        : { putOnHost: putOnHostIn(model.projectId, repositories, connections, putting, setPutting, onConnect) })}
      {...(model.error === null && toward.failed === null ? {} : { error: model.error ?? toward.failed?.message })}
      headingLevel={HEADING.part}
      // Where each clone is: this computer, or the workspace the window is on, by its name.
      mapText={{ ...text.map, ...(where.remote ? placedOn(where.name) : {}) }}
    />
  )
}

/** For each repository only on this computer: the hosts it can be put on, and the form that puts it on the one chosen. */
const putOnHostIn = (
  projectId: string,
  repositories: ReadonlyArray<ProjectRepository>,
  list: ConnectionList | null,
  putting: { readonly repository: string; readonly connection: string } | null,
  setPutting: (next: { readonly repository: string; readonly connection: string } | null) => void,
  onConnect: (opening: Opening) => void,
) => {
  const { ready, hosts } = hostChoices(list)
  const repository = repositories.find((one) => one.id === putting?.repository && one.host === null)
  const connection = ready.find((one) => one.id === putting?.connection)
  return {
    hosts,
    onPut: (id: string, host: string) => {
      // A host not connected yet connects first, over the page; then it's offered as the others are.
      if (ready.some((one) => one.id === host)) setPutting({ repository: id, connection: host })
      else onConnect({ service: host as Service })
    },
    putting:
      repository === undefined || connection === undefined
        ? null
        : {
            repository: repository.id,
            form: (
              <PutOnHost
                projectId={projectId}
                repository={repository.id}
                name={repository.name}
                branch={repository.branch ?? 'main'}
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
          },
  }
}
