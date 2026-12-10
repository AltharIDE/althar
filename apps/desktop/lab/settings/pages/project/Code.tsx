import { useState } from 'react'

import type { ProjectRepository, RepositoryHost } from '@althar/contracts'
import { BrandMark, Icon } from '@althar/ui/foundations'
import { IconButton } from '@althar/ui/primitives'

import { ArtifactsGroup } from '../../../../src/renderer/features/projectSettings/ArtifactsGroup'
import { CloneInto } from '../../../../src/renderer/features/repositories/CloneInto'
import { useRepositories } from '../../../../src/renderer/features/repositories/useRepositories'
import { text as frontText, trackerIdOf } from '../../../../src/renderer/features/project/front'
import { productBrand, productName } from '../../../../src/renderer/shared/words/products'
import { shortFolder } from '../../../../src/renderer/shared/words/folders'
import { useLook } from '../../state'
import { Drill, useDrill } from '../../system/Drill'
import { Block, Item, List, Note, Quiet, Row, Rows, Section } from '../../system/Page'
import type { BodyProps } from './ProjectBody'
import { OneSelect, useToward } from './Tasks'
import c from './code.module.css'

/*
 * Code and issues: its repositories, each where it is on this Mac and wired to where its work goes; then the trackers
 * its issues are on, or one quiet line where there are none; then where artifacts are saved. The wire is the page's
 * own: in A and C a short one at each repository's end, to its remote; in B a map, this Mac's folders as modules on the
 * left fanning into the host they push to, and a folder opening in place, as a computer does in Computers.
 */

type Repository = ProjectRepository

const onName = (repository: Repository) => (repository.host?.product == null ? 'its host' : productName(repository.host.product))

/** Where a repository's work goes: the host's mark and the path there, or that it's only here. */
function Remote({ repository }: { repository: Repository }) {
  const host = repository.host
  if (host === null) return <span className={c.only}>Only on this Mac</span>
  return (
    <span className={c.remote}>
      {host.product !== null && <BrandMark brand={productBrand(host.product)} size={13} />}
      <span className={c.remotePath}>{host.path}</span>
    </span>
  )
}

/** A and C: the folder wired to its remote, at the end of its row. */
function Wired({ repository }: { repository: Repository }) {
  return (
    <span className={c.wired}>
      <span className={repository.host === null ? undefined : c.wire} aria-hidden="true" />
      <Remote repository={repository} />
    </span>
  )
}

const signedIn = (host: RepositoryHost) => host.account !== null && host.account.state === 'ready'

/* ---- B · the map -------------------------------------------------------------------------------------------------- */

const MODULE = 54
const GAP = 8
const ROW = MODULE + GAP
const WIRES = 104

/** This Mac's folders as modules, each wired to the host it pushes to, the hosts at the middle of theirs. */
function RepositoryMap({
  repositories,
  onOpen,
  onConnect,
}: {
  repositories: ReadonlyArray<Repository>
  onOpen: (id: string) => void
  onConnect: () => void
}) {
  const [hovered, setHovered] = useState<string | null>(null)
  // By the host each goes to, so their wires don't cross; those only here last.
  const groups = [...new Map(repositories.flatMap((one) => (one.host === null ? [] : [[one.host.name, one.host] as const]))).values()].map(
    (host) => ({ host, repositories: repositories.filter((one) => one.host?.name === host.name) }),
  )
  const here = repositories.filter((one) => one.host === null)
  const ordered = [...groups.flatMap((group) => group.repositories), ...here]
  const middle = (i: number) => i * ROW + MODULE / 2
  const height = Math.max(0, ordered.length * ROW - GAP)
  const hostAt = (group: (typeof groups)[number]) => {
    const at = group.repositories.map((one) => middle(ordered.indexOf(one)))
    return at.reduce((sum, y) => sum + y, 0) / at.length
  }
  return (
    <div className={c.map} style={{ height }}>
      <div className={c.mapHere}>
        {ordered.map((one) => (
          <button
            key={one.id}
            type="button"
            className={c.module}
            onClick={() => onOpen(one.id)}
            onPointerEnter={() => setHovered(one.id)}
            onPointerLeave={() => setHovered(null)}
          >
            <span className={c.disc}>
              <Icon name="folder" size={14} />
            </span>
            <span className={c.moduleWords}>
              <span className={c.moduleName}>{one.name}</span>
              <span className={c.moduleLine}>{one.path === null ? 'Not on this Mac' : shortFolder(one.path)}</span>
            </span>
            <Icon name="chevron" size={12} className={c.moduleGo} />
          </button>
        ))}
      </div>
      <svg className={c.wires} width={WIRES} height={height} viewBox={`0 0 ${WIRES} ${height}`} aria-hidden="true">
        {groups.flatMap((group) => {
          const to = hostAt(group)
          return group.repositories.map((one) => {
            const from = middle(ordered.indexOf(one))
            return (
              <g key={one.id} data-lit={hovered === one.id || undefined} className={c.wireLine}>
                <path d={`M 4 ${from} C ${WIRES / 2} ${from}, ${WIRES / 2} ${to}, ${WIRES - 4} ${to}`} />
                <circle cx={4} cy={from} r={3} />
              </g>
            )
          })
        })}
        {groups.map((group) => (
          <circle key={group.host.name} cx={WIRES - 4} cy={hostAt(group)} r={3} className={c.wireEnd} />
        ))}
      </svg>
      <div className={c.mapHosts}>
        {groups.map((group) => (
          <div key={group.host.name} className={c.hostModule} style={{ top: hostAt(group) - 32 }}>
            <span className={c.hostDisc}>
              {group.host.product !== null && <BrandMark brand={productBrand(group.host.product)} size={18} />}
            </span>
            <span className={c.moduleWords}>
              <span className={c.moduleName}>{group.host.name}</span>
              {signedIn(group.host) ? (
                <span className={c.moduleLine}>Signed in as you</span>
              ) : (
                <button type="button" className={c.signIn} onClick={onConnect}>
                  Sign in
                </button>
              )}
            </span>
          </div>
        ))}
      </div>
    </div>
  )
}

/** B · a repository, opened in place: where it is, where its work goes, and the branch its tasks work toward. */
function RepositoryOpen({
  repository,
  toward,
  onLeaveOut,
  onBack,
}: {
  repository: Repository
  toward: ReturnType<typeof useToward>['each'][number] | undefined
  onLeaveOut: () => void
  onBack: () => void
}) {
  const url = repository.host?.url ?? null
  return (
    <Drill title={repository.name} back="Code and issues" onBack={onBack}>
      <Rows>
        <Row
          name="On this Mac"
          line={<code className={c.path}>{repository.path === null ? 'Not here' : shortFolder(repository.path)}</code>}
        />
        <Row
          name="Its work goes to"
          line={<Remote repository={repository} />}
          {...(url === null
            ? {}
            : {
                control: (
                  <Quiet icon="external" onClick={() => void window.open(url, '_blank')}>
                    {`Open on ${onName(repository)}`}
                  </Quiet>
                ),
              })}
        />
        {toward !== undefined && (
          <Row
            name="Work toward"
            tip="New tasks in this repository start from this branch, and their pull requests go into it. Tasks already made keep theirs."
            control={<OneSelect one={toward} />}
          />
        )}
      </Rows>
      <span className={c.leave}>
        <Quiet onClick={onLeaveOut}>{`Leave ${repository.name} out of the project`}</Quiet>
      </span>
    </Drill>
  )
}

export function Code({ projectId, trackers, list, onConnect, onConnections }: BodyProps) {
  const look = useLook()
  const model = useRepositories(projectId)
  const repos: ReadonlyArray<Repository> = model.repositories ?? []
  const toward = useToward(projectId, repos)
  const drill = useDrill()
  const [cloning, setCloning] = useState(false)
  const hosts = [...new Map(repos.flatMap((one) => (one.host === null ? [] : [[one.host.name, one.host] as const]))).values()]
  const signedOut = hosts.filter((one) => !signedIn(one))
  const opened = look === 'b' ? repos.find((one) => one.id === drill.at) : undefined
  if (opened !== undefined)
    return (
      <RepositoryOpen
        repository={opened}
        toward={toward.each.find((one) => one.id === opened.id)}
        onLeaveOut={() => {
          void model.leaveOut(opened.id)
          drill.back()
        }}
        onBack={drill.back}
      />
    )
  return (
    <>
      <Section
        title="Repositories"
        tip={`Where each is on this Mac, and the host its work is pushed to.${
          hosts.length === 0 ? '' : ` Althar is signed in to ${hosts.map((one) => one.name).join(' and ')} as you.`
        } Tasks work in their own copies of each, never in yours.`}
        action={
          <>
            <Quiet icon="plus" onClick={() => void model.add()}>
              Add a folder
            </Quiet>
            <Quiet icon="download" onClick={() => setCloning(!cloning)}>
              Clone
            </Quiet>
          </>
        }
      >
        {look !== 'b' &&
          signedOut.map((host) => (
            <Note key={host.name} tone="yours" action={<Quiet onClick={() => onConnect('all')}>Sign in</Quiet>}>
              {`Signed out of ${host.name}: its repositories’ work can’t be pushed`}
            </Note>
          ))}
        {look === 'b' ? (
          <RepositoryMap repositories={repos} onOpen={drill.open} onConnect={() => onConnect('all')} />
        ) : (
          <List>
            {repos.map((one) => {
              const url = one.host?.url ?? null
              return (
                <Item
                  key={one.id}
                  icon="folder"
                  name={one.name}
                  {...(one.path === null ? {} : { detail: shortFolder(one.path), mono: true })}
                  aside={<Wired repository={one} />}
                  actions={
                    <>
                      {url !== null && (
                        <IconButton
                          icon="external"
                          size="small"
                          label={`Open on ${onName(one)}`}
                          onClick={() => void window.open(url, '_blank')}
                        />
                      )}
                      <IconButton icon="close" size="small" label={`Leave ${one.name} out`} onClick={() => void model.leaveOut(one.id)} />
                    </>
                  }
                />
              )
            })}
          </List>
        )}
        {cloning && (
          <Block>
            <CloneInto model={model} list={list} have={repos} onDone={() => setCloning(false)} />
          </Block>
        )}
      </Section>
      <Section
        title="Trackers"
        tip="Where its issues are. Connected, an issue can become a task, and a task’s issue moves along with it."
        action={<Quiet onClick={onConnections}>Connections</Quiet>}
      >
        {trackers.length === 0 ? (
          <Note
            action={
              <Quiet icon="plug" onClick={() => onConnect('all')}>
                Connect a tracker
              </Quiet>
            }
          >
            None yet: Linear, Jira, GitHub, Trello or ClickUp
          </Note>
        ) : (
          <List>
            {trackers.map((one) => (
              <Item
                key={trackerIdOf(one)}
                mark={<BrandMark brand={productBrand(one.product)} size={16} />}
                name={frontText.issues(one)}
                detail={productName(one.product)}
                {...(one.bound === true ? { aside: 'Drafts go here' } : {})}
              />
            ))}
          </List>
        )}
      </Section>
      <ArtifactsGroup projectId={projectId} />
    </>
  )
}
