import { TitleBar } from '@althar/ui/chrome'
import { Icon } from '@althar/ui/foundations'
import { Button, Problem } from '@althar/ui/primitives'
import { words } from '@althar/words'

import type { WorkspacesHost, RemoteWorkspace } from '../../../workspaces/workspaces'
import type { Host } from '../../data/Services'
import { useHostChrome } from '../../shared/window/useWindowChrome'
import { Chip } from './WorkspaceConnections'
import { Working } from './ConnectWorkspace'
import { glyphOf, whereOf } from './useWorkspaces'
import s from './Workspaces.module.css'

const text = words.app.connections.workspaceOpening

/*
 * A workspace's window before it first connects: the workspace's name and host, and
 * how it is going; where it couldn't connect, why, with Try again, or Go back
 * to the window it took the place of (closing it where it opened apart). The
 * workspace leads its bar, as it does once the window is open.
 */
export function WorkspaceOpening({
  host,
  workspaces,
  workspace,
  problem,
}: {
  host: Host
  workspaces: WorkspacesHost
  workspace: RemoteWorkspace
  problem: string | null
}) {
  const chrome = useHostChrome(host)
  return (
    <div className={s.opening}>
      <TitleBar {...chrome} end={<Chip workspaces={workspaces} />}>
        <Chip workspaces={workspaces} place="start" />
      </TitleBar>
      <main className={s.openingBody}>
        <Icon name={problem === null ? glyphOf(workspace) : 'unlinked'} size={28} className={s.openingGlyph} />
        <h1 className={s.openingName}>{workspace.name}</h1>
        <span className={s.target} data-words={workspace.wsl !== undefined || undefined}>
          {whereOf(workspace)}
        </span>
        <div className={s.openingState}>
          {problem === null ? (
            <Working>
              {workspace.wsl !== undefined
                ? words.app.connections.wsl.connecting(workspace.wsl.distro)
                : workspace.https === undefined
                  ? text.overSsh
                  : text.securely}
            </Working>
          ) : (
            <>
              <Problem size="small">{problem}</Problem>
              <span className={s.openingActions}>
                <Button onClick={() => host.window('back')}>{text.goBack}</Button>
                <Button variant="signal" onClick={() => void workspaces.reconnect().catch(() => undefined)}>
                  {text.tryAgain}
                </Button>
              </span>
            </>
          )}
        </div>
      </main>
    </div>
  )
}
