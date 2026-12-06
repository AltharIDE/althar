import type { HomeProjects, HomesHost, HomesOverview, RemoteHome } from '../../src/homes/homes'
import { ConnectHome } from '../../src/renderer/features/homes/ConnectHome'
import { ManageHomes } from '../../src/renderer/features/homes/ManageHomes'
import { type LabHome, runningOf } from './world'

/*
 * The app's own Connect a home and Manage homes, over a homes host the lab
 * makes up: a home checks as found after a moment, connecting it answers at
 * once, and opening a home (or one of its projects) from Manage homes takes
 * this window there, in place, rather than opening a window of its own.
 */

const never = () => Promise.reject(new Error('Not in the lab'))
const off = () => () => {}

const remoteOf = (home: LabHome): RemoteHome =>
  home.kind === 'cloud'
    ? { id: home.key, name: home.name, homeId: home.key, https: { origin: `https://${home.where ?? home.name}` } as never }
    : { id: home.key, name: home.name, homeId: home.key, ssh: { target: home.where ?? home.name } }

const overviewOf = (homes: readonly LabHome[], on: string | null): HomesOverview => {
  const others = homes.filter((home) => home.kind !== 'here')
  const projects = (home: LabHome): HomeProjects => ({
    live: home.standing === 'live',
    list: home.projects.map((project) => ({
      id: project.id,
      name: project.name,
      ink: project.ink,
      working: home.standing === 'live' ? project.running.length : 0,
      yours: home.standing === 'live' ? project.needs.length : 0,
    })),
  })
  return {
    homes: others.map(remoteOf),
    windows: Object.fromEntries(
      homes
        .filter((home) => home.key === on || (on === null && home.standing !== 'asleep'))
        .map((home) => [home.kind === 'here' ? 'local' : home.key, home.standing === 'down' ? 'disconnected' : 'connected']),
    ),
    projects: Object.fromEntries(homes.map((home) => [home.kind === 'here' ? 'local' : home.key, projects(home)])),
    opened: Object.fromEntries(others.map((home) => [home.key, Date.now() - (runningOf(home) > 0 ? 40 : 3 * 24 * 60) * 60_000])),
  }
}

export interface LabHost {
  readonly homes: readonly LabHome[]
  /** The home the window is on; none where every home is in it (C). */
  readonly on: string | null
  /** A home, or one of its projects, asked for: the window goes there. */
  readonly open: (home: string, project?: string) => void
  /** A home connected: its name, and where it's reached. */
  readonly connected: (name: string, target: string) => void
}

const hostOf = ({ homes, on, open, connected }: LabHost): HomesHost => {
  let target = ''
  return {
    state: () => Promise.resolve({ current: { kind: 'local' }, connection: 'local' }),
    list: () => Promise.resolve(homes.filter((home) => home.kind !== 'here').map(remoteOf)),
    overview: () => Promise.resolve(overviewOf(homes, on)),
    inspect: (ssh) => {
      target = ssh.target
      return new Promise((resolve) =>
        setTimeout(
          () =>
            resolve({
              checkId: 'check-1',
              homeId: 'home_01a2f9c3e7d84b51a0c6',
              hostDeviceId: 'dev_01a2f9c3',
              apiVersion: 9,
              version: '0.11.2',
              target: ssh.target,
            }),
          900,
        ),
      )
    },
    connect: (_checkId, name) => {
      connected(name, target)
      return Promise.resolve()
    },
    save: () => Promise.resolve(),
    open: (id, projectId) => {
      open(id === 'local' ? 'here' : id, projectId)
      return Promise.resolve()
    },
    openNew: (id) => {
      open(id === 'local' ? 'here' : id)
      return Promise.resolve()
    },
    rename: () => Promise.resolve(),
    change: () => Promise.resolve(),
    forget: () => Promise.resolve(),
    restore: () => Promise.resolve(),
    cancelCheck: () => Promise.resolve(),
    reconnect: never,
    report: () => {},
    onState: off,
    onOverview: off,
    onOpen: off,
    onProject: off,
    onNewProject: off,
  }
}

export function ConnectDialog({ host, onClose }: { host: LabHost; onClose: () => void }) {
  return <ConnectHome homes={hostOf(host)} onClose={onClose} />
}

export function ManageDialog({ host, onClose, onConnect }: { host: LabHost; onClose: () => void; onConnect: () => void }) {
  return (
    <ManageHomes
      homes={hostOf(host)}
      overview={overviewOf(host.homes, host.on)}
      here={{ current: { kind: 'local' }, connection: 'local' }}
      onClose={onClose}
      onConnect={onConnect}
    />
  )
}
