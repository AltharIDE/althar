import { useState } from 'react'

import type { ProjectRepository } from '@althar/contracts'
import { BrandMark } from '@althar/ui/foundations'
import { IconButton } from '@althar/ui/primitives'

import { ArtifactsGroup } from '../../../../src/renderer/features/projectSettings/ArtifactsGroup'
import { useSetups } from '../../../../src/renderer/features/projectSettings/useSetups'
import { CloneInto } from '../../../../src/renderer/features/repositories/CloneInto'
import { useRepositories } from '../../../../src/renderer/features/repositories/useRepositories'
import { text as frontText, trackerIdOf } from '../../../../src/renderer/features/project/front'
import { productBrand, productName } from '../../../../src/renderer/shared/words/products'
import { shortFolder } from '../../../../src/renderer/shared/words/folders'
import { useLook } from '../../state'
import { Block, Item, List, Note, Quiet, Section } from '../../system/Page'
import type { BodyProps } from './ProjectBody'
import { SetupOpen } from './Running'
import { OneSelect, useToward } from './Tasks'
import c from './code.module.css'

/*
 * Code and issues: its repositories, one list, each where it is on this Mac and where its work goes, with what it
 * can do on hover; then the trackers its issues are on, or one quiet line where there are none; then where artifacts
 * are saved. In B a repository is where all of its own is kept: the branch its tasks work toward beside it, and its
 * setup and teardown under it, opened.
 */

type Repository = ProjectRepository

/** Where a repository's work goes, as its row ends: the host's mark and the path there, or that it's only here. */
function HostAside({ repository }: { repository: Repository }) {
  const host = repository.host
  if (host === null) return <span className={c.only}>Only on this Mac</span>
  return (
    <span className={c.host}>
      {host.product !== null && <BrandMark brand={productBrand(host.product)} size={13} />}
      <span className={c.hostPath}>{host.path}</span>
    </span>
  )
}

/** What a repository's row can do: open it on its host, or leave it out; as icons on hover, or in words where opened. */
function Ends({ repository, onLeaveOut, words = false }: { repository: Repository; onLeaveOut: () => void; words?: boolean }) {
  const url = repository.host?.url ?? null
  const on = `Open on ${repository.host?.product == null ? 'its host' : productName(repository.host.product)}`
  const out = `Leave ${repository.name} out`
  const open = () => {
    if (url !== null) window.open(url, '_blank')
  }
  return words ? (
    <>
      {url !== null && (
        <Quiet icon="external" onClick={open}>
          {on}
        </Quiet>
      )}
      <Quiet onClick={onLeaveOut}>{out}</Quiet>
    </>
  ) : (
    <>
      {url !== null && <IconButton icon="external" size="small" label={on} onClick={open} />}
      <IconButton icon="close" size="small" label={out} onClick={onLeaveOut} />
    </>
  )
}

export function Code({ projectId, trackers, list, onConnect, onConnections }: BodyProps) {
  const look = useLook()
  const model = useRepositories(projectId)
  const repos: ReadonlyArray<Repository> = model.repositories ?? []
  const toward = useToward(projectId, repos)
  const setups = useSetups(projectId)
  const [cloning, setCloning] = useState(false)
  const [chosen, setChosen] = useState<string | null>(null)
  const hosts = [...new Map(repos.flatMap((one) => (one.host === null ? [] : [[one.host.name, one.host] as const]))).values()]
  const signedOut = hosts.filter((one) => one.account === null || one.account.state !== 'ready')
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
        {signedOut.map((host) => (
          <Note key={host.name} tone="yours" action={<Quiet onClick={() => onConnect('all')}>Sign in</Quiet>}>
            {`Signed out of ${host.name}: its repositories’ work can’t be pushed`}
          </Note>
        ))}
        <List>
          {repos.map((one) => {
            const each = toward.each.find((that) => that.id === one.id)
            const setup = setups.shown(one.id, one.setup)
            const opened = chosen === one.id
            return (
              <Item
                key={one.id}
                icon="folder"
                name={one.name}
                {...(look === 'b'
                  ? {
                      detail: (
                        <span className={c.both}>
                          <HostAside repository={one} />
                          {one.path !== null && <span className={c.folder}>{shortFolder(one.path)}</span>}
                        </span>
                      ),
                    }
                  : { ...(one.path === null ? {} : { detail: shortFolder(one.path), mono: true }), aside: <HostAside repository={one} /> })}
                {...(look === 'b' ? {} : { actions: <Ends repository={one} onLeaveOut={() => void model.leaveOut(one.id)} /> })}
                {...(look === 'b'
                  ? {
                      control:
                        each === undefined ? undefined : (
                          <span className={c.toward}>
                            toward <OneSelect one={each} />
                          </span>
                        ),
                      opened,
                      onOpen: () => setChosen(opened ? null : one.id),
                      open: (
                        <div className={c.open}>
                          <SetupOpen
                            repository={one}
                            setup={setup}
                            onChange={setups.change as never}
                            onClear={(id) => setups.change(id, null)}
                            failed={setups.failed}
                          />
                          <span className={c.openEnds}>
                            <Ends repository={one} onLeaveOut={() => void model.leaveOut(one.id)} words />
                          </span>
                        </div>
                      ),
                    }
                  : {})}
              />
            )
          })}
        </List>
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
