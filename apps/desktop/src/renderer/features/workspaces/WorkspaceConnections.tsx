import { useEffect, useId } from 'react'
import { useNavigate } from '@tanstack/react-router'
import { ChromeButton } from '@althar/ui/chrome'
import { chord, keys, Icon } from '@althar/ui/foundations'
import { Button, Menu, MenuGroup, MenuItem, MenuSeparator, Spinner, VisuallyHidden } from '@althar/ui/primitives'
import { words } from '@althar/words'

import type { WorkspaceState, WorkspacesHost, WorkspacesOverview } from '../../../workspaces/workspaces'
import type { Host } from '../../data/Services'
import { useServices } from '../../data/Services'
import { useWorkers } from '../../shared/computers/useWorkers'
import { device } from '../../shared/words/device'
import { ConnectWorkspace } from './ConnectWorkspace'
import { ManageWorkspaces } from './ManageWorkspaces'
import { PhonesDialog } from '../phones/PhonesDialog'
import { SetupChip } from './SetUp'
import { type AHome, goesElsewhere, useOtherWorkspaces } from '../../shared/computers/otherWorkspaces'
import {
  workspacesUi,
  glyphOf,
  livenessOf,
  openedAgo,
  whereOf,
  useWorkspaceSetup,
  useWorkspacesOverview,
  useWorkspaceState,
  useWorkspacesUi,
} from './useWorkspaces'
import { useWindowWorkspace } from './windowWorkspace'
import { useFeaturesOf } from '../../shared/window/features'
import s from './Workspaces.module.css'

/*
 * The window's workspace in its bar. With another workspace to go to, the workspace it's on
 * leads the bar, before its tabs: its glyph and name, a violet dot where
 * something waits on the person in another workspace, and a dropped connection
 * said in it with Reconnect beside it, the window staying as it was, readable.
 * Its menu, Computers, is every workspace with what waits there or how it stands;
 * picking one takes this window there in place, the workspace it was on parked
 * behind it until the person comes back (main/windows/windowPlaces.ts), and
 * picking it with ⌘, Ctrl or Shift held opens it in a window of its own.
 * With no other workspace yet, this computer's window has the plug at the bar's
 * end, as before, for its first. Then Connect a workspace…, Manage workspaces…; Add a
 * worker… and Manage workers…, in Settings › Computers, where the window can
 * reach it; then Pair a phone… for the window's workspace, where the window may
 * pair one with it.
 */

const SHORTCUT = chord(keys.mod, keys.shift, 'H')

const text = words.app.connections.workspaceMenu

/** Where the window's workspace goes in its bar: before the tabs, or the plug at the end. */
export type HomePlace = 'start' | 'end'

/** The workspace's workers, from the menu: adding one, and Settings › Computers, where they are. Where the window has none to reach, not offered. */
export interface MenuWorkers {
  readonly onAdd: () => void
  readonly onManage: () => void
  /** It has workers already, so there are some to manage. */
  readonly any: boolean
}

/**
 * How a workspace stands in the workspaces' menu, after its name: how many calls wait on the person there (a number), or else
 * how many tasks run there, that its connection dropped, or when it was last opened (words); nothing for this computer
 * with nothing going on.
 */
export const standingOf = (
  workspace: AHome,
  overview: WorkspacesOverview | null,
  ago: (at: number | undefined) => string,
): number | string | null => {
  if (workspace.yours > 0) return workspace.yours
  if (workspace.working > 0) return text.running(workspace.working)
  if (workspace.local) return null
  const saved = overview?.workspaces.find((one) => one.id === workspace.id)
  if (saved !== undefined && livenessOf(overview, saved) === 'down') return text.disconnected
  return ago(overview?.opened[workspace.id])
}

/** What waits on the person in a workspace, after its name in the menu: the tabs' violet dot, and how many. */
function Yours({ n }: { n: number }) {
  return (
    <span className={s.yours}>
      <span className={s.dot} aria-hidden="true" />
      {n}
      <VisuallyHidden>{text.needYou(n)}</VisuallyHidden>
    </span>
  )
}

/** The menu of workspaces, from the chip. */
function WorkspacesMenu({
  workspaces,
  here,
  overview,
  others,
  go,
  trigger,
  workers,
  phones = false,
}: {
  workspaces: WorkspacesHost
  here: WorkspaceState
  overview: WorkspacesOverview | null
  /** Every workspace but this window's, this computer first. */
  others: readonly AHome[]
  go: (workspace: AHome, apart: boolean) => void
  trigger: React.ReactElement
  workers?: MenuWorkers | undefined
  /** Pair a phone… is offered: the window may pair one with its workspace. */
  phones?: boolean | undefined
}) {
  const { menu, problem } = useWorkspacesUi()
  const saved = overview?.workspaces ?? []
  const remote = here.current.kind !== 'local' ? here.current.workspace : null
  const item = (workspace: AHome) => {
    const standing = standingOf(workspace, overview, openedAgo)
    const target = saved.find((one) => one.id === workspace.id)
    return (
      <MenuItem
        key={workspace.id}
        lead={<Icon name={workspace.local ? 'computer' : target === undefined ? 'home' : glyphOf(target)} />}
        {...(standing === null ? {} : { hint: typeof standing === 'number' ? <Yours n={standing} /> : standing })}
        {...(target === undefined
          ? {}
          : {
              description: (
                <span className={s.target} data-words={target.wsl !== undefined || undefined}>
                  {whereOf(target)}
                </span>
              ),
            })}
        onSelect={(pick) => go(workspace, pick.apart)}
      >
        {workspace.name}
      </MenuItem>
    )
  }
  return (
    <Menu
      label={text.label}
      trigger={trigger}
      align={goesElsewhere(here, overview) ? 'start' : 'end'}
      width={300}
      descriptions="under"
      open={menu}
      onOpenChange={(open) => workspacesUi.set({ menu: open, ...(open ? {} : { problem: null }) })}
    >
      {problem !== null && (
        <>
          <p className={s.menuProblem} role="alert">
            {problem}
          </p>
          <MenuSeparator />
        </>
      )}
      {remote !== null && here.connection === 'disconnected' && (
        <>
          <MenuItem
            icon="reload"
            {...(here.problem === undefined ? {} : { description: here.problem })}
            onSelect={() => void workspaces.reconnect().catch(() => undefined)}
          >
            {text.reconnect}
          </MenuItem>
          <MenuSeparator />
        </>
      )}
      <MenuGroup label={text.workspaces}>
        <MenuItem
          lead={<Icon name={remote === null ? 'computer' : glyphOf(remote)} />}
          hint={text.thisWindow}
          {...(remote === null
            ? {}
            : {
                description: (
                  <span className={s.target} data-words={remote.wsl !== undefined || undefined}>
                    {whereOf(remote)}
                  </span>
                ),
              })}
          onSelect={() => workspacesUi.set({ menu: false })}
        >
          {remote === null ? device.This : remote.name}
        </MenuItem>
        {others.map(item)}
      </MenuGroup>
      <MenuSeparator />
      <MenuItem icon="plus" onSelect={() => workspacesUi.set({ dialog: 'connect' })}>
        {text.connectWorkspace}
      </MenuItem>
      {saved.length > 0 && (
        <MenuItem icon="gear" onSelect={() => workspacesUi.set({ dialog: 'manage' })}>
          {text.manageWorkspaces}
        </MenuItem>
      )}
      {workers !== undefined && (
        <>
          <MenuSeparator />
          <MenuItem icon="plus" onSelect={workers.onAdd}>
            {text.addWorker}
          </MenuItem>
          {workers.any && (
            <MenuItem icon="worker" onSelect={workers.onManage}>
              {text.manageWorkers}
            </MenuItem>
          )}
        </>
      )}
      {phones && (
        <>
          <MenuSeparator />
          <MenuItem icon="phone" onSelect={() => workspacesUi.set({ dialog: 'phones' })}>
            {text.pairPhone}
          </MenuItem>
        </>
      )}
    </Menu>
  )
}

/**
 * The window's workspace in its bar, where it goes (`place`): before the tabs where the window has another workspace to go to,
 * the plug at the end where it has none. Drawn at both, it shows at the one that's right.
 */
export function HomeButton({ place = 'end' }: { place?: HomePlace }) {
  const { host } = useServices()
  const { canPair } = useWindowWorkspace()
  const navigate = useNavigate()
  const { menu } = useWorkspacesUi()
  // Read while the menu is open, so Manage workers… is there where the workspace has some.
  const listed = useWorkers(menu)
  const computers = () => void navigate({ to: '/settings/$section', params: { section: 'computers' } })
  const workers: MenuWorkers = {
    onAdd: () => {
      workspacesUi.set({ addWorker: true })
      computers()
    },
    onManage: computers,
    any: (listed?.workers.length ?? 0) > 0,
  }
  return host.workspaces === undefined ? null : (
    <>
      <Chip workspaces={host.workspaces} place={place} workers={workers} phones={canPair} />
      {canPair && place === 'end' && <PhonesFromMenu workspaces={host.workspaces} />}
    </>
  )
}

/** Pair a phone…, opened from the menu: here, with the window's services, which the dialog reaches the workspace through. */
function PhonesFromMenu({ workspaces }: { workspaces: WorkspacesHost }) {
  const here = useWorkspaceState(workspaces)
  const { dialog } = useWorkspacesUi()
  if (dialog !== 'phones' || here === null) return null
  return (
    <PhonesDialog
      workspace={here.current.kind === 'local' ? text.thisMac : here.current.workspace.name}
      onClose={() => workspacesUi.set({ dialog: null })}
    />
  )
}

export function Chip({
  workspaces,
  place = 'end',
  workers,
  phones,
}: {
  workspaces: WorkspacesHost
  place?: HomePlace
  workers?: MenuWorkers | undefined
  phones?: boolean | undefined
}) {
  const { here, overview, others, going, go } = useOtherWorkspaces(workspaces)
  const setup = useWorkspaceSetup(workspaces)
  const { dialog } = useWorkspacesUi()
  const described = useId()
  const leads = here !== null && goesElsewhere(here, overview)
  const drawn = here !== null && (place === 'start') === leads
  useEffect(() => {
    if (!drawn) return
    workspacesUi.set({ chips: workspacesUi.get().chips + 1 })
    return () => workspacesUi.set({ chips: workspacesUi.get().chips - 1, menu: false })
  }, [drawn])
  if (here === null || !drawn) return null
  const menu = (trigger: React.ReactElement) => (
    <WorkspacesMenu
      workspaces={workspaces}
      here={here}
      overview={overview}
      others={others}
      go={go}
      workers={workers}
      phones={phones}
      trigger={trigger}
    />
  )
  // A workspace being set up with its dialog closed: where it's got to, beside the chip, and a press brings it back.
  const setting =
    setup !== null && dialog !== 'connect' ? (
      <SetupChip setup={setup} onShow={() => workspacesUi.set({ dialog: 'connect', menu: false })} />
    ) : null
  if (!leads)
    return (
      <span className={s.chipRow}>
        {setting}
        {menu(<ChromeButton icon="plug" label={text.label} kbd={SHORTCUT} compact />)}
      </span>
    )
  const remote = here.current.kind === 'local' ? null : here.current.workspace
  const name = remote === null ? device.This : remote.name
  const down = here.connection === 'disconnected'
  const connecting = here.connection === 'connecting'
  const elsewhere = others.some((workspace) => workspace.yours > 0)
  const state =
    remote === null
      ? null
      : down
        ? 'disconnected'
        : connecting
          ? 'reconnecting'
          : remote.wsl !== undefined
            ? 'wsl'
            : remote.https === undefined
              ? 'ssh'
              : 'connected'
  return (
    <span className={s.chipRow}>
      {menu(
        <button
          type="button"
          className={`${s.chip} ${s.leading}`}
          data-down={down || undefined}
          title={remote === null ? undefined : whereOf(remote)}
          aria-label={text.chip(going ?? name, going === null ? state : null, text.label)}
          {...(elsewhere ? { 'aria-describedby': described } : {})}
        >
          {going !== null || connecting ? (
            <Spinner size="small" />
          ) : (
            <Icon name={down ? 'unlinked' : remote === null ? 'computer' : glyphOf(remote)} size={15} />
          )}
          <span className={s.chipName}>{going ?? name}</span>
          {going === null && down && <span className={s.chipDown}>{text.disconnected}</span>}
          {going === null && connecting && <span className={s.chipQuiet}>{text.reconnecting}</span>}
          <Icon name="chevronD" size={12} className={s.chev} />
          {elsewhere && (
            <span className={s.elsewhere} id={described}>
              <VisuallyHidden>{text.elsewhere}</VisuallyHidden>
            </span>
          )}
        </button>,
      )}
      {remote !== null && down && going === null && (
        <Button size="small" onClick={() => void workspaces.reconnect().catch(() => undefined)}>
          {text.reconnect}
        </Button>
      )}
      {setting}
    </span>
  )
}

/**
 * What opens over the window for its workspaces: Connect a workspace, or Manage workspaces.
 * File › Computers… (⌘⇧H, Ctrl+Shift+H) opens the chip's menu where there is a
 * chip; Connect a workspace where there isn't one yet.
 */
export function WorkspaceConnections({ host }: { host: Host; ready?: boolean }) {
  const { dialog } = useWorkspacesUi()
  const here = useWorkspaceState(host.workspaces)
  const overview = useWorkspacesOverview(host.workspaces)
  // Whether Connect a workspace says the relay: the person's Althar account on (its feature flag), followed as it changes.
  const accounts = useFeaturesOf(host).accounts
  useEffect(() => {
    const show = () => {
      const { chips } = workspacesUi.get()
      if (chips > 0) workspacesUi.set({ menu: true, dialog: null })
      else workspacesUi.set({ menu: false, dialog: (overview?.workspaces.length ?? 0) > 0 ? 'manage' : 'connect' })
    }
    const off = host.workspaces?.onOpen(show)
    window.addEventListener('althar:show-workspaces', show)
    return () => {
      off?.()
      window.removeEventListener('althar:show-workspaces', show)
    }
  }, [host.workspaces, overview])
  if (host.workspaces === undefined) return null
  const close = () => workspacesUi.set({ dialog: null })
  if (dialog === 'connect')
    return (
      <ConnectWorkspace
        workspaces={host.workspaces}
        first={overview !== null && overview.workspaces.length === 0}
        onClose={close}
        said={host}
        accounts={accounts}
      />
    )
  if (dialog === 'manage')
    return (
      <ManageWorkspaces
        workspaces={host.workspaces}
        overview={overview}
        here={here}
        onClose={close}
        onConnect={() => workspacesUi.set({ dialog: 'connect' })}
        said={host}
      />
    )
  return null
}
