import { useState } from 'react'

import type { ConnectionList, ProjectRepository, RepositoryHost } from '@althar/contracts'
import { ChangeTarget, HostReach } from '@althar/ui/foundations'
import { Problem } from '@althar/ui/primitives'
import { type MapHost, type MapRepository } from '@althar/ui/setup'
import { ProjectRepositories } from '@althar/ui/screens'

import { device } from '../../shared/words/device'
import { shortFolder } from '../../shared/words/folders'
import { PartPending, pendingText } from '../../shared/window/Pending'
import { productBrand } from '../../shared/words/products'
import type { WorkTowardModel } from '../../shared/repositories/useWorkToward'
import { type Opening, openingFor } from '../connections/ConnectDialog'
import { useHomeName } from '../homes/useHomes'
import { HEADING, projectSectionText } from '../projectSettings/sections'
import { CloneInto } from './CloneInto'
import { RepositoryPage } from './RepositoryPage'
import s from './Repositories.module.css'
import type { RepositoriesModel } from './useRepositories'

/*
 * A project's repositories, in its settings: the kit's map of them, each folder on this computer a module fanning into
 * the code host its work goes to, pressed to open the repository's own page (RepositoryPage). A folder is added through
 * the system's picker or dropped on them, or a repository cloned into it, chosen as a new project's is; a host their
 * work goes to is connected, or signed in to again, over the page, as the section connects a tracker.
 */

/** Where a clone is, said of the home a window on another computer is on: on runner-1, not this Mac. */
export const placeOf = (home: { readonly remote: boolean; readonly name: string }) => (home.remote ? home.name : device.this)

export const text = {
  /** Under the heading's ⓘ: what they are, and where tasks work, never in the person's own. */
  note: (place: string, worktrees: string | null) =>
    `Where each is on ${place}, and the host its work goes to. Tasks work in their own worktrees${
      worktrees === null ? '' : `, in ${worktrees}`
    }, never in yours.`,
  map: (place: string) => ({ here: `On ${place}`, elsewhere: `Not on ${place}`, staysHere: `Its work stays on ${place}.` }),
}

const TARGETS = { upstream: ChangeTarget.Upstream, fork: ChangeTarget.Fork, upstream_branch: ChangeTarget.UpstreamBranch } as const

/** A host by what its repositories share: the code host and its instance, or, for one Althar doesn't know, its address. */
export const hostId = (host: RepositoryHost) => `${host.product ?? 'elsewhere'}:${host.instance ?? host.name}`

/** Whether Althar reaches the host, as the person's sign-in there stands. */
export const reachOf = (host: RepositoryHost): HostReach =>
  host.product === null
    ? HostReach.Unknown
    : host.account === null
      ? HostReach.NotConnected
      : host.account.state === 'ready'
        ? HostReach.Connected
        : HostReach.SignInAgain

/** A repository as the kit's map draws it: where it is here, and where its work goes. */
export const entryOf = (repository: ProjectRepository): MapRepository => ({
  id: repository.id,
  name: repository.name,
  ...(repository.path === null
    ? {}
    : { where: shortFolder(repository.folder === null ? repository.path : `${repository.path}/${repository.folder}`) }),
  ...(repository.host === null
    ? {}
    : {
        remote: { host: hostId(repository.host), path: repository.host.path },
        ...(repository.fork === null
          ? {}
          : {
              fork: {
                upstream: repository.fork.upstream,
                target: TARGETS[repository.fork.target],
                ...(repository.fork.canPush === null ? {} : { canPush: repository.fork.canPush }),
              },
            }),
      }),
})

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

/** What connecting a host opens: its own walk in, or its sign-in again, where Althar knows it; else every connection. */
export const openingOfHost = (connections: ConnectionList | null, host: RepositoryHost | undefined): Opening =>
  host === undefined || host.product === null ? 'all' : openingFor(connections, host.product, host.instance)

export function Repositories({
  model,
  connections,
  onConnect,
  onOpen,
  focused,
  opened,
}: {
  model: RepositoriesModel
  /** The code hosts and trackers connected, for what connecting a host opens on. */
  connections: ConnectionList | null
  /** Connects a host the work goes to, over the page: its walk in, or all of them where it is connected. */
  onConnect: (opening: Opening) => void
  /** Opens a repository's own page, in place of the section's. */
  onOpen: (id: string) => void
  /** The repository whose page the person came back from: its card has the focus again. */
  focused?: string
  /** A repository's own page, open in place of the section's: which, the branch new tasks work toward, and the way back. */
  opened?: { readonly id: string; readonly toward: WorkTowardModel; readonly onBack: () => void }
}) {
  const home = useHomeName()
  // A repository being chosen to clone into it.
  const [cloning, setCloning] = useState(false)
  const repositories = model.repositories
  if (repositories === null)
    return model.error === null ? <PartPending label={pendingText.page} /> : <Problem className={s.error}>{model.error}</Problem>
  const place = placeOf(home)
  const open = opened === undefined ? undefined : repositories.find((one) => one.id === opened.id)
  if (opened !== undefined && open !== undefined)
    return (
      <RepositoryPage
        repository={open}
        model={model}
        toward={opened.toward}
        connections={connections}
        onConnect={onConnect}
        place={place}
        back={projectSectionText.code.title}
        headingLevel={HEADING.part}
        onBack={opened.onBack}
      />
    )
  return (
    <ProjectRepositories
      note={text.note(place, model.worktrees)}
      repositories={repositories.map(entryOf)}
      hosts={hostsOf(repositories)}
      reading={model.reading}
      adding={model.adding}
      onAdd={() => void model.add()}
      onDrop={(files) => void model.addDropped(files)}
      onClone={() => setCloning((now) => !now)}
      cloning={cloning ? <CloneInto model={model} list={connections} have={repositories} onDone={() => setCloning(false)} /> : null}
      onOpen={onOpen}
      onConnect={(id) =>
        onConnect(
          openingOfHost(
            connections,
            repositories.flatMap((repository) => (repository.host === null ? [] : [repository.host])).find((one) => hostId(one) === id),
          ),
        )
      }
      {...(focused === undefined ? {} : { focused })}
      {...(model.error === null ? {} : { error: model.error })}
      headingLevel={HEADING.part}
      mapText={text.map(place)}
    />
  )
}
