import type { ReactNode } from 'react'

import type { Service } from '@althar/contracts'
import { BrandMark, Icon } from '@althar/ui/foundations'
import { Button, LinkButton, Menu, MenuItem, Select } from '@althar/ui/primitives'
import {
  NewRepositoryFields,
  SetupConnectRow,
  SetupDrop,
  SetupFixed,
  SetupPick,
  SetupPicks,
  SetupRepositories,
  SetupSection,
  SetupSource,
  SetupWays,
  SetupZone,
} from '@althar/ui/setup'

import { device } from '../../shared/words/device'
import { ConnectFlow } from '../connections/ConnectFlow'
import { useConnect } from '../connections/useConnect'
import { cloneFolders, type Draft, type DraftFolder } from './draft'
import s from './NewProject.module.css'
import type { SetupActions, SetupModel } from './useSetup'

/*
 * A new project's setup, beside its name: where its code comes from, three
 * ways side by side, and under them the one chosen; where its code lives;
 * and where its issues go. A host or tracker not connected yet connects in
 * place, where it was asked for, its walk where the list or the choices
 * were, and back to them once it ends.
 */

export const text = {
  code: 'Where its code lives',
  issues: 'Issues',
  here: (home: string) => `Only on ${home}`,
  hereNote: 'Finished work merges into main here',
  newOn: (thing: string, host: string) => `A new ${thing} on ${host}`,
  thenNew: (thing: string) => `Then a new ${thing} there`,
  none: 'None for now',
  noneNote: 'Link a tracker any time in its settings',
  orOthers: (names: readonly string[]) => (names.length === 0 ? '' : `Or ${names.join(', or ')}`),
  team: 'Where on it',
  readingTeams: 'Reading…',
  tryAgain: 'Try again',
  ownersFailed: (host: string) => `Where it can go on ${host} couldn’t be read.`,
  back: 'Back',
  into: (where: string) => `Into ${where}`,
  chooseWhere: 'Choose where it goes',
  change: 'Change',
  cloneWhere: 'Where it’s cloned to',
  folder: {
    empty: 'Empty. Git starts in it on main, with a first commit.',
    none: 'No git yet. It starts on main, with what’s in it as the first commit.',
    unborn: 'Git, with no commits yet. What’s in it becomes the first, on its branch.',
    ready: (remote: string | null) => (remote === null ? `Git, with no remote: finished work merges here.` : null),
    project: (name: string) => `It’s ${name} already.`,
    back: (name: string) => `${name} was removed from Althar. It comes back as it was, with its own name, colour and settings.`,
    open: (name: string) => `Open ${name}`,
  },
  fresh: 'A new repository, on main',
  nameFirst: 'Name it first',
  chooseFresh: 'Choose where it goes…',
  /** On another computer's workspace, where it goes is the workspace's usual place. */
  freshOn: (home: string) => `Start it on ${home}`,
  connect: 'Connect',
  connectTracker: 'Connect a tracker',
  add: 'Add a folder…',
  remove: (name: string) => `Leave out ${name}`,
}

/** A service's walk in, in place, with a way back to what was there before it. */
export function ConnectInPlace({ service, onDone: ended }: { service: Service; onDone: () => void }) {
  // Ended, the walk goes, and focus with it: back to the way chosen, so the keyboard still has the page.
  const onDone = () => {
    ended()
    requestAnimationFrame(() => document.querySelector<HTMLElement>('[data-way][aria-checked="true"]')?.focus())
  }
  const flow = useConnect({ service, onClose: onDone })
  return (
    <div className={s.inPlace}>
      <ConnectFlow model={flow} compact align="start" />
      <LinkButton
        className={s.inPlaceBack}
        onClick={() => {
          if (!flow.back()) onDone()
        }}
      >
        {text.back}
      </LinkButton>
    </div>
  )
}

/** A folder chosen, with what git it has, or what stops it, and what puts that right. */
function FolderCard({
  folder,
  onRemove,
  onOpen,
  several,
  back,
}: {
  folder: DraftFolder
  onRemove: () => void
  onOpen: (projectId: string) => void
  several: boolean
  /** The project removed from Althar that Create brings back, whose folder this is. */
  back: { readonly name: string } | null
}) {
  const project = folder.project
  const line: { tone: 'fine' | 'bad'; icon: 'branch' | 'lock' | 'folder' | 'reload'; said: ReactNode } | undefined =
    back !== null
      ? { tone: 'fine', icon: 'reload', said: text.folder.back(back.name) }
      : project !== null
        ? {
            tone: 'bad',
            icon: 'folder',
            said: (
              <>
                {text.folder.project(project.name)}{' '}
                <LinkButton onClick={() => onOpen(project.id)}>{text.folder.open(project.name)}</LinkButton>
              </>
            ),
          }
        : folder.git === 'none'
          ? { tone: 'fine', icon: 'branch', said: folder.empty ? text.folder.empty : text.folder.none }
          : folder.git === 'unborn'
            ? { tone: 'fine', icon: 'branch', said: text.folder.unborn }
            : !several && folder.remote === null
              ? { tone: 'fine', icon: 'branch', said: text.folder.ready(null) }
              : undefined
  return (
    <SetupSource
      mark={<Icon name="folder" size={18} />}
      name={folder.name}
      where={folder.where}
      {...(line === undefined ? {} : { line })}
      onChange={onRemove}
      text={{ change: several ? 'Leave out' : 'Change' }}
    />
  )
}

export function SetupSide({
  setup,
  draft,
  creating,
  onChoose,
  onLeaveOut,
  onReplace,
  onStartFresh,
  onChooseCloneInto,
  onOpenProject,
  dropping,
  only,
  workspaceName,
  folderWay,
  minHeight = 196,
}: {
  setup: SetupModel & SetupActions
  draft: Draft
  creating: boolean
  onChoose: () => void
  onLeaveOut: (path: string) => void
  onReplace: (path: string) => void
  onStartFresh: () => void
  /** Asks where a clone goes; without it, it goes in the usual place. */
  onChooseCloneInto?: () => void
  onOpenProject: (projectId: string) => void
  /** A folder is being dragged over the page. */
  dropping: boolean
  /** Only where its code comes from, as the first run's step for it is: where it lives and its issues are steps of their own. */
  only?: 'source'
  /**
   * Made on another computer's workspace: its name. Its code goes where that workspace
   * keeps code, so there's no choosing where; its folders are those it
   * found, in `folderWay`.
   */
  workspaceName?: string
  /** In place of the folders chosen: the consumer's own, as the first run's list of what this computer has. */
  folderWay?: ReactNode
  minHeight?: number
}) {
  const height = minHeight
  const folders = draft.folders.filter((folder) => folder.came === undefined)
  const madeNew = draft.folders.find((folder) => folder.came === 'new')
  const clones = setup.clones
  const clonedOf = (id: string) => draft.folders.find((folder) => folder.came === 'clone' && folder.clone === id)
  // Where those cloned go, said once under the list: the usual place, or the one chosen; not for one here already.
  const going = clones.find((clone) => clone.here === null)

  const body = (() => {
    if (setup.way === 'clone') {
      // Being cloned, or some cloned already: each, those still to clone filling as Create works through them.
      if (clones.length > 0 && (creating || clones.some((clone) => clonedOf(clone.id) !== undefined))) {
        const folders = cloneFolders(clones, draft.folders)
        return (
          <SetupZone>
            <div className={s.folders}>
              {clones.map((clone) => {
                const parts = clone.remote.split('/')
                const name = parts.at(-1) ?? clone.remote
                const cloned = clonedOf(clone.id)
                return (
                  <SetupSource
                    key={clone.id}
                    mark={clone.brand === null ? <Icon name="download" size={18} /> : <BrandMark brand={clone.brand} size={22} />}
                    owner={parts.slice(0, -1).join('/')}
                    name={name}
                    where={
                      cloned?.where ??
                      clone.here?.where ??
                      (clone.where === null ? clone.hostName : `${clone.where}/${folders.get(clone.id) ?? name}`)
                    }
                    filling={creating && setup.statuses.source === 'doing' && cloned === undefined}
                  />
                )
              })}
            </div>
          </SetupZone>
        )
      }
      return (
        <>
          <SetupRepositories
            hosts={setup.hosts}
            repositories={setup.repositories}
            failed={setup.failed}
            onRetry={setup.retry}
            limited={setup.limited}
            onWiden={setup.widen}
            query={draft.query}
            onQuery={setup.onQuery}
            pasted={setup.pasted}
            chosen={setup.chosen}
            onChoose={setup.choose}
            onConnect={(host) => setup.connect(host as Service)}
            connecting={
              setup.connecting !== null && ['github', 'gitlab', 'bitbucket'].includes(setup.connecting) ? (
                <ConnectInPlace service={setup.connecting} onDone={setup.endConnect} />
              ) : null
            }
            height={height}
          />
          {going !== undefined && (
            <p className={s.cloneWhere}>
              {going.where === null ? (
                onChooseCloneInto !== undefined && <LinkButton onClick={onChooseCloneInto}>{text.chooseWhere}</LinkButton>
              ) : (
                <>
                  <span>{text.into(going.where)}</span>
                  {onChooseCloneInto !== undefined && (
                    <LinkButton onClick={onChooseCloneInto} aria-label={`${text.change}: ${text.cloneWhere}`}>
                      {text.change}
                    </LinkButton>
                  )}
                </>
              )}
            </p>
          )}
        </>
      )
    }
    if (setup.way === 'new') {
      const fresh = draft.fresh
      if (fresh === null && madeNew === undefined)
        return (
          <SetupZone empty>
            <Icon name="create" size={18} />
            <Button size="small" icon="plus" onClick={onStartFresh} disabled={draft.name.trim() === ''}>
              {draft.name.trim() === '' ? text.nameFirst : workspaceName === undefined ? text.chooseFresh : text.freshOn(workspaceName)}
            </Button>
          </SetupZone>
        )
      const shown = madeNew ?? fresh
      return (
        <SetupZone>
          <SetupSource
            mark={<Icon name="create" size={18} />}
            name={shown?.name ?? ''}
            where={shown?.where ?? ''}
            facts={text.fresh}
            {...(madeNew === undefined && !creating && workspaceName === undefined ? { onChange: onStartFresh } : {})}
          />
        </SetupZone>
      )
    }
    if (folderWay !== undefined) return folderWay
    if (folders.length === 0 && draft.reading.length === 0) return <SetupDrop onChoose={onChoose} over={dropping} />
    return (
      <SetupZone>
        <div className={s.folders}>
          {folders.map((folder) => (
            <FolderCard
              key={folder.path}
              folder={folder}
              several={folders.length > 1}
              back={setup.back}
              onRemove={() => (folders.length > 1 ? onLeaveOut(folder.path) : onReplace(folder.path))}
              onOpen={onOpenProject}
            />
          ))}
          {draft.reading.map((reading) => (
            <SetupSource
              key={reading.key}
              mark={<Icon name="folder" size={18} />}
              name={reading.name ?? '…'}
              where={reading.where ?? ''}
              filling
            />
          ))}
          {folders.length > 0 && (
            <Button size="small" variant="quiet" icon="plus" onClick={onChoose} className={s.addFolder}>
              {text.add}
            </Button>
          )}
        </div>
      </SetupZone>
    )
  })()

  const home = setup.home
  const issues = setup.issues
  // Where its code lives and its issues, as steps of their own: not for a project removed from Althar, which comes back as it was.
  const rest = only === undefined && setup.back === null
  return (
    <fieldset className={s.fieldset} disabled={creating}>
      <div className={s.stack}>
        <SetupWays
          way={setup.way}
          onWay={setup.onWay}
          hosts={setup.hosts}
          minHeight={height + 40}
          // A folder of the workspace's own, on another computer's.
          {...(workspaceName === undefined ? {} : { text: { folderNote: `On ${workspaceName}` } })}
        >
          {body}
        </SetupWays>
        {rest && home.kind !== 'none' && !(home.kind === 'picks' && home.connected.length + home.away.length === 0) && (
          <SetupSection title={text.code} status={setup.statuses.home}>
            {home.kind === 'fixed' ? (
              <SetupFixed mark={home.brand === null ? <Icon name="download" size={14} /> : <BrandMark brand={home.brand} size={14} />}>
                {home.said}
              </SetupFixed>
            ) : setup.connecting !== null && home.away.some((one) => one.service === setup.connecting) ? (
              <ConnectInPlace service={setup.connecting} onDone={setup.endConnect} />
            ) : (
              <SetupPicks label={text.code}>
                {home.connected.map((host) => (
                  <SetupPick
                    key={host.id}
                    checked={home.value === host.id}
                    onChoose={() => setup.onHome(host.id)}
                    mark={<BrandMark brand={host.brand} size={16} />}
                    title={text.newOn(host.thing, host.name)}
                    {...(home.value === host.id ? {} : { note: `${home.owner ?? '…'}/${home.name}` })}
                  >
                    <NewRepositoryFields
                      owners={home.owners}
                      owner={home.owner}
                      onOwner={setup.onOwner}
                      name={home.name}
                      onName={setup.onRepoName}
                      visibility={home.private ? 'private' : 'public'}
                      onVisibility={(next) => setup.onPrivate(next === 'private')}
                      {...(draft.homeError !== null
                        ? { error: draft.homeError }
                        : home.ownersFailed
                          ? {
                              error: (
                                <>
                                  {text.ownersFailed(host.name)}{' '}
                                  <Button size="small" variant="quiet" onClick={home.retryOwners}>
                                    {text.tryAgain}
                                  </Button>
                                </>
                              ),
                            }
                          : {})}
                    />
                  </SetupPick>
                ))}
                {home.away.map((host) => (
                  <SetupConnectRow
                    key={host.service}
                    brand={host.brand}
                    title={host.name}
                    note={text.thenNew(host.thing)}
                    onConnect={() => setup.connect(host.service)}
                  />
                ))}
                <SetupPick
                  checked={home.value === 'here'}
                  onChoose={() => setup.onHome('here')}
                  mark={<Icon name="folder" size={15} />}
                  title={text.here(workspaceName ?? device.this)}
                  note={text.hereNote}
                />
              </SetupPicks>
            )}
          </SetupSection>
        )}
        {rest && (issues.host !== null || issues.trackers.length + issues.away.length > 0) && (
          <SetupSection title={text.issues} status={setup.statuses.issues}>
            {setup.connecting !== null && issues.away.some((one) => one.service === setup.connecting) ? (
              <ConnectInPlace service={setup.connecting} onDone={setup.endConnect} />
            ) : (
              <SetupPicks label={text.issues}>
                {issues.host !== null && (
                  <SetupPick
                    checked={issues.value === 'host'}
                    onChoose={() => setup.onIssues('host')}
                    mark={<BrandMark brand={issues.host.brand} size={16} />}
                    title={issues.host.name}
                    note={`On ${issues.host.where}`}
                  />
                )}
                {issues.trackers.map((tracker) => (
                  <SetupPick
                    key={tracker.id}
                    checked={issues.value === tracker.id}
                    onChoose={() => setup.onIssues(tracker.id)}
                    mark={<BrandMark brand={tracker.brand} size={16} />}
                    title={tracker.name}
                  >
                    <Select
                      variant="filled"
                      label={text.team}
                      width={260}
                      value={issues.container ?? ''}
                      onChange={setup.onContainer}
                      disabled={issues.containers === null}
                      options={
                        issues.containers === null
                          ? [{ value: '', label: text.readingTeams }]
                          : issues.containers.map((one) => ({ value: one.id, label: one.name }))
                      }
                    />
                  </SetupPick>
                ))}
                {issues.away[0] !== undefined && (
                  <SetupConnectRow
                    brand={issues.away[0].brand}
                    title={issues.away[0].name}
                    note={text.orOthers(issues.away.slice(1).map((one) => one.name))}
                    action={
                      <Menu
                        label={text.connectTracker}
                        trigger={
                          <Button size="small" trailingIcon="chevronD">
                            {text.connect}
                          </Button>
                        }
                      >
                        {issues.away.map((one) => (
                          <MenuItem
                            key={one.service}
                            lead={<BrandMark brand={one.brand} size={14} />}
                            onSelect={() => setup.connect(one.service)}
                          >
                            {one.name}
                          </MenuItem>
                        ))}
                      </Menu>
                    }
                  />
                )}
                <SetupPick
                  checked={issues.value === 'none'}
                  onChoose={() => setup.onIssues('none')}
                  mark={<Icon name="close" size={14} />}
                  title={text.none}
                  note={text.noneNote}
                />
              </SetupPicks>
            )}
          </SetupSection>
        )}
      </div>
    </fieldset>
  )
}
