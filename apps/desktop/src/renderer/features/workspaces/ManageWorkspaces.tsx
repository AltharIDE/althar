import { type RefObject, useEffect, useRef, useState } from 'react'
import { Icon, ProjectMark } from '@althar/ui/foundations'
import { ListMotion } from '@althar/ui/lib'
import { Button, Dialog, IconButton, LinkButton, LiveDot, Menu, MenuItem, MenuSeparator, Problem, Spinner } from '@althar/ui/primitives'

import type { WorkspaceProjects, WorkspaceState, WorkspacesHost, WorkspacesOverview, RemoteWorkspace } from '../../../workspaces/workspaces'
import { kitInk } from '../../shared/words/inks'
import { ConnectionFields, useEdit } from './EditConnection'
import { Identity } from './ConnectWorkspace'
import { type ExperimentalStore, useExperimental } from './experimental'
import { workspaceProblem, workspacesUi, keyOf, type Liveness, livenessOf, openedAgo } from './useWorkspaces'
import s from './ManageWorkspaces.module.css'

/*
 * Manage workspaces, by their projects. A workspace is known by what's on it, so each
 * shows its projects as the app shows projects everywhere, by their marks:
 * a cobalt arc where work runs and a violet dot where something waits on
 * the person, while a window on it is connected; quiet otherwise, as a window
 * on it last read them. Pressing a project opens it on its workspace, in this
 * window's place (main/windows/windowPlaces.ts); a workspace's ⋯ menu opens it in a
 * window of its own instead. This computer is the first workspace. What changes a workspace (its name, its
 * connection, Forget) is in its ⋯ menu, and acts in place; Forget at once,
 * with Undo, which main holds for a little while.
 */

/** How long Undo stays after Forget. Main holds the workspace a while longer. */
const UNDO_FOR = 8_000

type Editing = { readonly id: string; readonly what: 'name' | 'connection' } | null

export interface ManageProps {
  readonly workspaces: WorkspacesHost
  readonly overview: WorkspacesOverview | null
  /** This window's workspace. */
  readonly here: WorkspaceState | null
  readonly onClose: () => void
  readonly onConnect: () => void
  /** Where Workspaces being experimental is kept as said, once for every window. Without it, it isn't said. */
  readonly said?: ExperimentalStore | undefined
}

/**
 * The dialog itself takes focus as it opens, not its first project: opening Manage mustn't put a project under Enter. Only
 * where the person hasn't pressed or pointed at anything yet: a menu opened in that moment keeps its focus.
 */
const useQuietFocus = (inside: RefObject<HTMLElement | null>) => {
  useEffect(() => {
    let touched = false
    const touch = () => {
      touched = true
    }
    document.addEventListener('pointerdown', touch, true)
    document.addEventListener('keydown', touch, true)
    const frame = requestAnimationFrame(() => {
      const dialog = inside.current?.closest('[role=dialog]')
      if (!touched && dialog instanceof HTMLElement && dialog.contains(document.activeElement)) dialog.focus()
    })
    return () => {
      cancelAnimationFrame(frame)
      document.removeEventListener('pointerdown', touch, true)
      document.removeEventListener('keydown', touch, true)
    }
  }, [inside])
}

/**
 * The saved workspaces as the person sees them: a rename and a Forget show at
 * once, and main catches up behind; Undo puts a forgotten workspace back where
 * it was, at once too.
 */
const useSaved = (workspaces: WorkspacesHost, overview: WorkspacesOverview | null) => {
  const [names, setNames] = useState<ReadonlyMap<string, string>>(new Map())
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set())
  const [back, setBack] = useState<ReadonlyArray<{ workspace: RemoteWorkspace; at: number }>>([])
  const [last, setLast] = useState<{ workspace: RemoteWorkspace; at: number } | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const pending = useRef<Promise<unknown>>(Promise.resolve())
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const live = useRef(true)
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
      clearTimeout(timer.current)
    }
  }, [])
  const listed = overview?.workspaces ?? []
  // What main says now settles what was shown ahead of it.
  const settledNames = [...names].filter(([id, name]) => listed.find((workspace) => workspace.id === id)?.name !== name)
  if (settledNames.length !== names.size) setNames(new Map(settledNames))
  const settledBack = back.filter(({ workspace }) => !listed.some((one) => one.id === workspace.id))
  if (settledBack.length !== back.length) setBack(settledBack)
  const shown = listed
    .filter((workspace) => !hidden.has(workspace.id))
    .map((workspace) => {
      const name = names.get(workspace.id)
      return name === undefined ? workspace : { ...workspace, name }
    })
  for (const { workspace, at } of settledBack) shown.splice(Math.min(at, shown.length), 0, workspace)
  const unhide = (id: string) =>
    setHidden((was) => {
      const next = new Set(was)
      next.delete(id)
      return next
    })
  return {
    shown,
    last,
    problem,
    settled: () => pending.current,
    rename: (workspace: RemoteWorkspace, name: string) => {
      const trimmed = name.trim()
      if (trimmed === '' || trimmed === workspace.name) return
      setNames((was) => new Map(was).set(workspace.id, trimmed))
      setProblem(null)
      void workspaces.rename(workspace.id, trimmed).catch((error: unknown) => {
        if (!live.current) return
        setNames((was) => {
          const next = new Map(was)
          next.delete(workspace.id)
          return next
        })
        setProblem(workspaceProblem(error))
      })
    },
    forget: (workspace: RemoteWorkspace) => {
      const at = listed.findIndex((one) => one.id === workspace.id)
      setHidden((was) => new Set(was).add(workspace.id))
      setLast({ workspace, at })
      setProblem(null)
      clearTimeout(timer.current)
      timer.current = setTimeout(() => setLast(null), UNDO_FOR)
      pending.current = pending.current
        .then(() => workspaces.forget(workspace.id))
        .catch((error: unknown) => {
          if (!live.current) return
          unhide(workspace.id)
          setLast(null)
          setProblem(workspaceProblem(error))
        })
    },
    undo: () => {
      if (last === null) return
      const { workspace, at } = last
      setLast(null)
      clearTimeout(timer.current)
      unhide(workspace.id)
      setBack((was) => [...was, { workspace, at }])
      pending.current = pending.current
        .then(() => workspaces.restore(workspace.id))
        .catch((error: unknown) => {
          if (!live.current) return
          setBack((was) => was.filter((one) => one.workspace.id !== workspace.id))
          setProblem(workspaceProblem(error))
        })
    },
  }
}

export function ManageWorkspaces({ workspaces, overview, here, onClose, onConnect, said }: ManageProps) {
  const saved = useSaved(workspaces, overview)
  const [editing, setEditing] = useState<Editing>(null)
  const list = useRef<HTMLUListElement>(null)
  useQuietFocus(list)
  const ownKey = here !== null && here.current.kind !== 'local' ? here.current.workspace.workspaceId : 'local'
  const experimental = useExperimental(said, s.experimental)
  const open = (id: string, projectId?: string) => {
    onClose()
    void saved
      .settled()
      .then(() => workspaces.open(id, projectId))
      .catch(() => undefined)
  }
  /** Its window, on New project. */
  const openNew = (id: string) => {
    onClose()
    void saved
      .settled()
      .then(() => workspaces.openNew(id))
      .catch(() => undefined)
  }
  /** In a window of its own, beside this one, where the window can; in this one's place where it can't. */
  const openApart = (id: string) => {
    onClose()
    void saved
      .settled()
      .then(() => (workspaces.openApart === undefined ? workspaces.open(id) : workspaces.openApart(id)))
      .catch(() => undefined)
  }
  return (
    <Dialog
      title="Workspaces"
      width={600}
      tall
      onClose={onClose}
      onEscapeKeyDown={(event) => {
        if (editing === null) return
        event.preventDefault()
        setEditing(null)
      }}
      actions={<Button onClick={onClose}>Done</Button>}
    >
      {experimental}
      <ListMotion within={list} enter="grow">
        <ul className={s.workspaces} ref={list}>
          <li data-move="local" className={s.workspace}>
            <div className={s.head}>
              <span className={s.glyph}>
                <Icon name="computer" size={15} />
              </span>
              <span className={s.words}>
                <span className={s.name}>This computer</span>
              </span>
              {ownKey === 'local' && (
                <span className={s.status}>
                  <LiveDot />
                  This window
                </span>
              )}
            </div>
            <Shelf
              projects={overview?.projects.local}
              local
              onOpen={(projectId) => open('local', projectId)}
              onWelcome={() => open('local')}
              onNew={() => openNew('local')}
            />
          </li>
          {saved.shown.map((workspace) => (
            <Workspace
              key={workspace.id}
              workspace={workspace}
              workspaces={workspaces}
              here={here}
              overview={overview}
              editing={editing?.id === workspace.id ? editing.what : null}
              onEdit={(what) => setEditing(what === null ? null : { id: workspace.id, what })}
              onRename={(name) => saved.rename(workspace, name)}
              onOpen={(projectId) => open(workspace.id, projectId)}
              onOpenApart={() => openApart(workspace.id)}
              onNew={() => openNew(workspace.id)}
              onForget={() => {
                setEditing(null)
                saved.forget(workspace)
              }}
            />
          ))}
          <li data-move="add" className={s.workspace}>
            <button type="button" className={s.add} onClick={onConnect}>
              <span className={s.glyph}>
                <Icon name="plus" size={15} />
              </span>
              Connect a workspace
            </button>
          </li>
        </ul>
      </ListMotion>
      {saved.problem !== null && <Problem size="small">{saved.problem}</Problem>}
      {saved.last !== null && (
        <output className={s.undo}>
          <span className={s.undoWords}>Forgot {saved.last.workspace.name}.</span>
          <Button size="small" variant="quiet" onClick={saved.undo}>
            Undo
          </Button>
        </output>
      )}
    </Dialog>
  )
}

/** Setting up a security key for a workspace: in its menu, and the line under it while the browser has it. */
export const keyText = {
  setUp: 'Set up a security key…',
  opening: 'Opening your browser…',
  opened: 'Finish setting up the key in your browser.',
  again: 'Try again',
}

/** Where a workspace stands, in a word or two: this window, its window and how it is connected, or when it was last opened. */
const statusOf = (workspace: RemoteWorkspace, live: Liveness, here: WorkspaceState | null, overview: WorkspacesOverview | null) => {
  if (live === 'down') return 'Disconnected'
  if (live === 'connecting') return 'Connecting…'
  if (live === 'live')
    return here !== null && here.current.kind !== 'local' && here.current.workspace.workspaceId === workspace.workspaceId
      ? 'This window'
      : 'Open'
  return openedAgo(overview?.opened[workspace.id])
}

function Workspace({
  workspace,
  workspaces,
  here,
  overview,
  editing,
  onEdit,
  onRename,
  onOpen,
  onOpenApart,
  onNew,
  onForget,
}: {
  workspace: RemoteWorkspace
  workspaces: WorkspacesHost
  here: WorkspaceState | null
  overview: WorkspacesOverview | null
  editing: 'name' | 'connection' | null
  onEdit: (what: 'name' | 'connection' | null) => void
  onRename: (name: string) => void
  /** In this window's place: on one of its projects, where one is given. */
  onOpen: (projectId?: string) => void
  /** In a window of its own, beside this one. */
  onOpenApart: () => void
  /** Its window, on New project. */
  onNew: () => void
  onForget: () => void
}) {
  const live = livenessOf(overview, workspace)
  const own = here !== null && here.current.kind !== 'local' && here.current.workspace.workspaceId === workspace.workspaceId
  const enrollKey = own && workspace.https !== undefined && live === 'live' ? workspaces.enrollApprovalKey : undefined
  const [copied, setCopied] = useState(false)
  // A security key for this workspace's permission answers (ADR-089): set up in the browser, from a page the workspace serves.
  const [keySetup, setKeySetup] = useState<{ state: 'opening' | 'opened' | 'failed'; message: string } | null>(null)
  const setUpKey =
    enrollKey === undefined
      ? undefined
      : () => {
          setKeySetup({ state: 'opening', message: keyText.opening })
          void enrollKey().then(
            () => setKeySetup({ state: 'opened', message: keyText.opened }),
            (error: unknown) => setKeySetup({ state: 'failed', message: workspaceProblem(error) }),
          )
        }
  useEffect(() => {
    if (!copied) return
    const timer = setTimeout(() => setCopied(false), 1600)
    return () => clearTimeout(timer)
  }, [copied])
  return (
    <li data-move={workspace.id} className={s.workspace} data-editing={editing ?? undefined}>
      <div className={s.head}>
        <span className={s.glyph} data-down={live === 'down' || undefined}>
          <Icon name={live === 'down' ? 'unlinked' : 'home'} size={15} />
        </span>
        <span className={s.words}>
          {editing === 'name' ? (
            <NameField name={workspace.name} onDone={(name) => (name === null ? onEdit(null) : (onRename(name), onEdit(null)))} />
          ) : (
            <span className={s.name} title={workspace.name}>
              {workspace.name}
            </span>
          )}
          <span className={s.host} title={workspace.ssh?.target ?? workspace.https?.origin ?? ''} role={copied ? 'status' : undefined}>
            {copied ? 'Identity copied' : (workspace.ssh?.target ?? workspace.https?.origin ?? '')}
          </span>
        </span>
        <span className={s.status} data-down={live === 'down' || undefined}>
          {live === 'live' && <LiveDot />}
          {live === 'connecting' && <LiveDot ping />}
          {live === 'down' && <span className={s.dropped} aria-hidden="true" />}
          {statusOf(workspace, live, here, overview)}
        </span>
        <Menu
          label={workspace.name}
          align="end"
          trigger={<IconButton icon="more" label={`${workspace.name}, more`} size="small" className={s.more} />}
        >
          {!own && (
            <MenuItem icon="external" onSelect={(pick) => (pick.apart ? onOpenApart() : onOpen())}>
              Open
            </MenuItem>
          )}
          {!own && (
            <MenuItem icon="tab" onSelect={onOpenApart}>
              Open in a new window
            </MenuItem>
          )}
          <MenuItem icon="pencil" onSelect={() => onEdit('name')}>
            Rename
          </MenuItem>
          <MenuItem icon="plug" onSelect={() => onEdit('connection')}>
            Edit connection
          </MenuItem>
          {setUpKey !== undefined && (
            <MenuItem icon="lock" disabled={keySetup?.state === 'opening'} onSelect={setUpKey}>
              {keyText.setUp}
            </MenuItem>
          )}
          <MenuItem
            icon="copy"
            onSelect={() => {
              setCopied(true)
              void navigator.clipboard?.writeText(workspace.workspaceId).catch(() => setCopied(false))
            }}
          >
            Copy identity
          </MenuItem>
          <MenuSeparator />
          <MenuItem icon="remove" tone="danger" onSelect={onForget}>
            Forget
          </MenuItem>
        </Menu>
      </div>
      {keySetup?.state === 'failed' ? (
        <Problem
          size="small"
          className={s.keyProblem}
          {...(setUpKey === undefined
            ? {}
            : {
                action: (
                  <LinkButton onClick={setUpKey} className={s.keyAction}>
                    {keyText.again}
                  </LinkButton>
                ),
              })}
        >
          {keySetup.message}
        </Problem>
      ) : (
        keySetup !== null && (
          <output className={s.keyLine}>
            {keySetup.state === 'opening' ? <Spinner size="small" /> : <Icon name="external" size={12} className={s.keyMark} />}
            <span>{keySetup.message}</span>
          </output>
        )
      )}
      {editing === 'connection' ? (
        <Connection workspace={workspace} workspaces={workspaces} onDone={() => onEdit(null)} />
      ) : (
        <Shelf
          projects={overview?.projects[keyOf(workspace)]}
          live={live === 'live'}
          onOpen={onOpen}
          onWelcome={() => onOpen()}
          onNew={onNew}
        />
      )}
    </li>
  )
}

/** A name changed in place: kept as it's left (Enter, or moving away), put back with Escape. */
function NameField({ name, onDone }: { name: string; onDone: (name: string | null) => void }) {
  const [value, setValue] = useState(name)
  const done = useRef(false)
  const finish = (kept: string | null) => {
    if (done.current) return
    done.current = true
    onDone(kept === null || kept.trim() === '' ? null : kept)
  }
  return (
    <input
      className={s.nameField}
      value={value}
      maxLength={120}
      aria-label="Name"
      data-own-escape
      spellCheck={false}
      // oxlint-disable-next-line jsx-a11y/no-autofocus -- Rename was pressed to type the name; the field takes the keys.
      autoFocus
      onFocus={(event) => event.currentTarget.select()}
      onChange={(event) => setValue(event.currentTarget.value)}
      onBlur={() => finish(value)}
      onKeyDown={(event) => {
        if (event.key === 'Enter') {
          event.preventDefault()
          finish(value)
        }
        if (event.key === 'Escape') {
          event.preventDefault()
          event.stopPropagation()
          finish(null)
        }
      }}
    />
  )
}

/** What a project is doing, in a few words; known only while a window on its workspace is connected. */
const doing = (working: number, yours: number) => {
  if (yours > 0) return working > 0 ? `${working} running, needs you` : 'Needs you'
  return working > 0 ? `${working} running` : 'Nothing running'
}

/**
 * The projects on a workspace, each a press from being opened there, and New
 * project after them, opening its window on it; with none, a press opens its
 * window on its welcome, to make one.
 */
function Shelf({
  projects,
  live = projects?.live === true,
  local = false,
  onOpen,
  onWelcome,
  onNew,
}: {
  projects: WorkspaceProjects | undefined
  live?: boolean
  local?: boolean
  onOpen: (projectId: string) => void
  onWelcome: () => void
  onNew: () => void
}) {
  if (projects === undefined)
    return <p className={s.empty}>{local ? 'Its projects show here once a window on it opens.' : 'Open it to see its projects here.'}</p>
  if (projects.list.length === 0)
    return (
      <p className={s.empty}>
        No projects yet. <LinkButton onClick={onWelcome}>New project</LinkButton>
      </p>
    )
  const alive = live && projects.live
  return (
    <ul className={s.shelf} data-rest={!alive || undefined}>
      {projects.list.map((project) => (
        <li key={project.id}>
          <button type="button" className={s.project} title={project.name} onClick={() => onOpen(project.id)}>
            <ProjectMark
              seed={project.id}
              ink={kitInk(project.ink as Parameters<typeof kitInk>[0])}
              size={28}
              running={alive && project.working > 0}
              yours={alive && project.yours > 0}
              quiet={!alive}
              className={s.mark}
            />
            <span className={s.projectName}>{project.name}</span>
            {alive && <span className={s.doing}>{doing(project.working, project.yours)}</span>}
          </button>
        </li>
      ))}
      <li>
        <button type="button" className={`${s.project} ${s.adding}`} onClick={onNew}>
          <span className={s.addMark} aria-hidden="true">
            <Icon name="plus" size={14} />
          </span>
          <span className={s.projectName}>New project</span>
        </button>
      </li>
    </ul>
  )
}

/** A workspace's connection, changed in place of its projects: checked before it's kept, with its identity beneath. */
function Connection({ workspace, workspaces, onDone }: { workspace: RemoteWorkspace; workspaces: WorkspacesHost; onDone: () => void }) {
  if (workspace.ssh === undefined)
    return (
      <div className={s.edit}>
        <p>To change this secure connection, pair a new connection with a code from the host.</p>
        <Identity workspaceId={workspace.workspaceId} />
        <div className={s.done}>
          <Button size="small" variant="quiet" onClick={onDone}>
            Close
          </Button>
          <Button size="small" onClick={() => workspacesUi.set({ dialog: 'connect' })}>
            Pair a new connection…
          </Button>
        </div>
      </div>
    )
  return <SshConnection workspace={workspace} workspaces={workspaces} onDone={onDone} />
}

function SshConnection({
  workspace,
  workspaces,
  onDone,
}: {
  workspace: import('../../../workspaces/workspaces').SshRemoteWorkspace
  workspaces: WorkspacesHost
  onDone: () => void
}) {
  const edit = useEdit(workspaces, workspace)
  return (
    <div className={s.edit}>
      <ConnectionFields edit={edit} workspace={workspace} />
      {!edit.dirty && !edit.checking && (
        <span className={s.done}>
          <Button size="small" variant="quiet" onClick={onDone}>
            Close
          </Button>
        </span>
      )}
    </div>
  )
}
