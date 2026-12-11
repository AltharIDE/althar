import { useState } from 'react'

import type { ConnectionList } from '@althar/contracts'
import { BrandMark } from '@althar/ui/foundations'
import { Button, Menu, MenuItem, Problem } from '@althar/ui/primitives'
import {
  ControlLine,
  type ServiceConnection,
  type ServiceOption,
  SettingDrill,
  SettingGroup,
  SettingItem,
  SettingItems,
} from '@althar/ui/setup'

import { PartPending } from '../../shared/window/Pending'
import { ReadFailed } from '../../shared/window/ReadFailed'
import { ConnectFlow } from './ConnectFlow'
import { type Connecting, connectionsOf, servicesOf, text as connectionsText } from './ConnectionsView'
import { useConnect } from './useConnect'
import type { ConnectionsModel } from './useConnections'
import { hostOf, hostsCode, SERVICES } from './ways'

/*
 * Settings › Code hosts and trackers: the code hosts, then the trackers, each a section whose ⓘ says what that kind is
 * for. Each service is a module: its mark, its name, and where Althar stands there, with Connect at its end while it
 * isn't connected; once it is, a module for each connection, by where it reaches where that isn't the hosted service,
 * saying who Althar is there, or in violet that it is signed out, with Sign in again; Disconnect on hover. Adding another
 * of a connected service, a company's own server or another of Linear's workspaces, is the section's action. Connect,
 * Sign in again and Add open the service's walk in, in place of the page, as a module opens; it comes back as the walk
 * ends. On another computer's home they are that home's, connected there from here; an older home that can't connect
 * one from here offers its update in their place.
 */

export const text = {
  kinds: {
    hosts: {
      title: 'Code hosts',
      note: 'Where your projects’ code is. Connected, Althar opens pull requests there and follows their checks and review comments.',
    },
    trackers: {
      title: 'Trackers',
      note: 'Where your issues are. Connected, an issue can become a task, and a task’s issue moves along with it.',
    },
  },
  notConnected: 'Not connected',
  connected: (login: string) => `Connected as ${login}`,
  signedOut: (login: string) => `Signed out as ${login}`,
  connect: 'Connect',
  /** Connect's name for a screen reader, saying which it connects. */
  connectOne: (service: string) => `Connect ${service}`,
  signInAgain: 'Sign in again',
  signInAgainTo: (which: string) => `Sign in again to ${which}`,
  disconnect: 'Disconnect',
  disconnectOne: (which: string) => `Disconnect ${which}`,
  add: { server: 'Add a server…', workspace: 'Add a workspace…', either: 'Add…' },
  /** In the menu, where more than one service takes another. */
  addOne: { server: (service: string) => `A ${service} server`, workspace: (service: string) => `A ${service} workspace` },
  addLabel: { server: 'Add a server', workspace: 'Add a workspace', either: 'Add a server or a workspace' },
  back: connectionsText.backToList,
}

type Kind = keyof typeof text.kinds

/** Another of a connected service, added beside it: a company's own server, or another of its workspaces. */
interface Adding {
  readonly service: ServiceOption
  readonly kind: 'server' | 'workspace'
}

/** A walk in, open in place of the page, under the name of the module it opened from. */
interface Walking {
  readonly connecting: Connecting
  readonly title: string
}

const isService = (id: string): id is Connecting['service'] => (SERVICES as ReadonlyArray<string>).includes(id)

/** Where a connection reaches, where it isn't the hosted service: its workspace, or its server. */
const whereOf = (connection: ServiceConnection): string | undefined =>
  connection.workspace ?? (connection.instance === undefined ? undefined : hostOf(connection.instance))

/** A connected service takes another: a company's own server where it runs on one, else another workspace where it has them. */
const addsOf = (services: ReadonlyArray<ServiceOption>, connections: ReadonlyArray<ServiceConnection>): ReadonlyArray<Adding> =>
  services.flatMap((service): ReadonlyArray<Adding> => {
    if (!connections.some((connection) => connection.service === service.id)) return []
    if (service.selfHosted === true) return [{ service, kind: 'server' }]
    if (service.workspaces === true) return [{ service, kind: 'workspace' }]
    return []
  })

export function CodeHostsSection({ model }: { model: ConnectionsModel }) {
  const [walking, setWalking] = useState<Walking | null>(null)
  if (walking !== null)
    return (
      <SettingDrill title={walking.title} back={text.back} onBack={() => setWalking(null)}>
        <Walk connecting={walking.connecting} onEnd={() => setWalking(null)} />
      </SettingDrill>
    )
  const list = model.list
  if (list === null) return model.error === null ? <PartPending label={connectionsText.reading} /> : <ReadFailed error={model.error} />
  return (
    <>
      {(['hosts', 'trackers'] as const).map((kind) => (
        <KindSection key={kind} kind={kind} list={list} model={model} onWalk={setWalking} />
      ))}
      {model.error !== null && <Problem size="small">{model.error}</Problem>}
    </>
  )
}

/** One kind of service, as a section of modules: the code hosts, or the trackers. */
function KindSection({
  kind,
  list,
  model,
  onWalk,
}: {
  kind: Kind
  list: ConnectionList
  model: ConnectionsModel
  onWalk: (walking: Walking) => void
}) {
  // The section's ⓘ says what the kind is for, so a service says only where the projects' code is on it.
  const services = servicesOf(list, { what: false }).filter(
    (service) => isService(service.id) && hostsCode(service.id) === (kind === 'hosts'),
  )
  if (services.length === 0) return null
  const connections = connectionsOf(list)
  const words = text.kinds[kind]
  const adds = addsOf(services, connections)
  const add = (one: Adding) => {
    if (!isService(one.service.id)) return
    onWalk({
      connecting: one.kind === 'server' ? { service: one.service.id, server: true } : { service: one.service.id },
      title: one.service.name,
    })
  }
  return (
    <SettingGroup title={words.title} note={words.note} {...(adds.length === 0 ? {} : { action: <AddAction adds={adds} onAdd={add} /> })}>
      <SettingItems label={words.title}>
        {services.flatMap((service) => {
          const picture = service.brand === undefined ? { icon: 'plug' as const } : { mark: <BrandMark brand={service.brand} size={16} /> }
          const mine = connections.filter((connection) => connection.service === service.id)
          if (mine.length === 0)
            return [
              <SettingItem
                key={service.id}
                {...picture}
                name={service.name}
                detail={service.what === undefined ? text.notConnected : `${text.notConnected} · ${service.what}`}
                control={
                  <Button
                    size="small"
                    aria-label={text.connectOne(service.name)}
                    onClick={() => {
                      if (isService(service.id)) onWalk({ connecting: { service: service.id }, title: service.name })
                    }}
                  >
                    {text.connect}
                  </Button>
                }
              />,
            ]
          return mine.map((connection) => {
            const where = whereOf(connection)
            const name = where === undefined ? service.name : `${service.name} · ${where}`
            const which = where ?? service.name
            return (
              <SettingItem
                key={connection.id}
                {...picture}
                name={name}
                detail={
                  connection.needsSignIn === true ? (
                    <ControlLine tone="yours">{text.signedOut(connection.account)}</ControlLine>
                  ) : (
                    text.connected(connection.account)
                  )
                }
                actions={
                  <Button
                    variant="quiet"
                    size="small"
                    aria-label={text.disconnectOne(which)}
                    onClick={() => void model.disconnect(connection.id)}
                  >
                    {text.disconnect}
                  </Button>
                }
                {...(connection.needsSignIn === true
                  ? {
                      control: (
                        <Button
                          size="small"
                          variant="signal"
                          aria-label={text.signInAgainTo(which)}
                          onClick={() => {
                            if (isService(service.id)) onWalk({ connecting: { service: service.id, again: connection.id }, title: name })
                          }}
                        >
                          {text.signInAgain}
                        </Button>
                      ),
                    }
                  : {})}
              />
            )
          })
        })}
      </SettingItems>
    </SettingGroup>
  )
}

/** The section's Add: another of the one service that takes one, or a menu of those that do. */
function AddAction({ adds, onAdd }: { adds: ReadonlyArray<Adding>; onAdd: (one: Adding) => void }) {
  const [only] = adds
  if (only !== undefined && adds.length === 1)
    return (
      <Button variant="quiet" size="small" icon="plus" onClick={() => onAdd(only)}>
        {text.add[only.kind]}
      </Button>
    )
  const kinds = new Set(adds.map((one) => one.kind))
  const kind = kinds.size === 1 && only !== undefined ? only.kind : 'either'
  return (
    <Menu
      label={text.addLabel[kind]}
      align="end"
      trigger={
        <Button variant="quiet" size="small" icon="plus">
          {text.add[kind]}
        </Button>
      }
    >
      {adds.map((one) => (
        <MenuItem key={`${one.service.id}-${one.kind}`} onSelect={() => onAdd(one)}>
          {text.addOne[one.kind](one.service.name)}
        </MenuItem>
      ))}
    </Menu>
  )
}

/** A walk in, in place of the page; back to it as the walk ends. */
function Walk({ connecting, onEnd }: { connecting: Connecting; onEnd: () => void }) {
  const flow = useConnect({ ...connecting, onClose: onEnd })
  return <ConnectFlow model={flow} align="start" />
}
