import { useState } from 'react'

import type { ConnectionList, ConnectPlace, Service } from '@althar/contracts'
import { Heading, LinkButton, Problem } from '@althar/ui/primitives'
import { Connections, type ServiceConnection, type ServiceOption } from '@althar/ui/setup'

import { PartPending } from '../../shared/window/Pending'
import { ReadFailed } from '../../shared/window/ReadFailed'
import { ConnectFlow } from './ConnectFlow'
import s from './Connections.module.css'
import { useConnect } from './useConnect'
import type { ConnectionsModel } from './useConnections'
import { hostOf, hostsCode, SERVICES, serviceBrand, serviceName, serviceOf } from './ways'

/*
 * The code hosts and trackers Althar reaches for the person, drawn by the
 * kit: each service, who they are signed in as there, or the one press that
 * connects it. Connect, Sign in again, Add a server and Add a workspace
 * (another of Linear's, beside the first, ADR-059) open the service's walk
 * in: where the host has a place for it (a dialog over a project holds
 * it at the card's width), it opens there; otherwise, as on the welcome's
 * steps, here, in place of the list. Settings draws them as modules of its
 * own (CodeHostsSection), on the same model and walk.
 */

export const text = {
  label: 'Code hosts and trackers',
  /** Side by side, as a dialog shows them: what each kind is for. */
  columns: {
    hosts: { title: 'Code hosts', note: 'Pull requests, their checks and review comments' },
    trackers: { title: 'Trackers', note: 'Issues become tasks, and tasks move their issues' },
  },
  what: { host: 'Pull requests', tracker: 'Issues' },
  /** Where a project's code is, on a service not connected. */
  here: (project: string) => `${project}’s code is here`,
  on: (project: string, host: string) => `${project}’s code is on ${host}`,
  reading: 'Reading the connections',
  backToList: 'Back to code hosts and trackers',
  /** Back from a walk in, to one kind's list. */
  backTo: { hosts: 'Back to code hosts', trackers: 'Back to trackers' },
}

/** One kind of service: the code hosts, or the trackers. */
export type ServiceKind = 'hosts' | 'trackers'

/** A walk in to open: a service, a connection to sign in again, or a company's own server. */
export interface Connecting {
  readonly service: Service
  readonly again?: string
  readonly server?: boolean
}

const HOSTED = /^https:\/\/(github\.com|gitlab\.com|bitbucket\.org)$/

/** Where the projects' code is on a service, in a few words: Kestrel's code is here. */
const whereOf = (places: ReadonlyArray<ConnectPlace>): string | undefined => {
  const [first] = places
  if (first === undefined) return undefined
  return HOSTED.test(first.webUrl) ? text.here(first.project) : text.on(first.project, hostOf(first.webUrl))
}

/** The services as the kit lists them, in their order: each with where the projects' code is on it, or what it is for. */
export const servicesOf = (list: ConnectionList, { what = true }: { readonly what?: boolean } = {}): ReadonlyArray<ServiceOption> =>
  SERVICES.flatMap((service) => {
    const products = list.products.filter((product) => product.service === service)
    if (products.length === 0) return []
    const where = whereOf(list.places.filter((place) => serviceOf(list.products, place.product) === service))
    const said = where ?? (what ? (hostsCode(service) ? text.what.host : text.what.tracker) : undefined)
    return [
      {
        id: service,
        name: serviceName(service),
        brand: serviceBrand(service),
        ...(said === undefined ? {} : { what: said }),
        ...(products.some((product) => product.selfHosted) ? { selfHosted: true } : {}),
        ...(products.some((product) => product.workspaces === true) ? { workspaces: true } : {}),
      },
    ]
  })

/** The connections as the kit lists them, by service: who, and where, when it isn't the hosted service, or in which workspace. */
export const connectionsOf = (list: ConnectionList): ReadonlyArray<ServiceConnection> =>
  list.connections.map((connection) => {
    const product = list.products.find((option) => option.product === connection.product)
    return {
      id: connection.id,
      service: product?.service ?? connection.product,
      account: connection.account.login,
      ...(connection.webUrl === product?.hostedUrl ? {} : { instance: connection.webUrl }),
      ...(connection.workspace === undefined || connection.workspace === null ? {} : { workspace: connection.workspace.name }),
      ...(connection.state === 'reauth_required' ? { needsSignIn: true } : {}),
    }
  })

const isService = (id: string): id is Service => (SERVICES as ReadonlyArray<string>).includes(id)

export interface ConnectionsViewProps {
  model: ConnectionsModel
  /** Code hosts beside trackers, each column saying what that kind is for. */
  columns?: boolean
  /** Opens a walk in where the host has a place for it; without it, the walk opens here, in place of the list. */
  onConnect?: (connecting: Connecting) => void
  /** Only one kind, as one list: the code hosts, or the trackers, as a step of the welcome asks. */
  only?: ServiceKind
}

/**
 * The services, in one list, or with `columns` the code hosts beside the
 * trackers, each saying what that kind is for, so its services needn't.
 */
export function ConnectionsView({ model, columns = false, onConnect, only }: ConnectionsViewProps) {
  const [here, setHere] = useState<Connecting | null>(null)
  const open = onConnect ?? setHere
  if (here !== null)
    return (
      <ConnectingHere connecting={here} back={only === undefined ? text.backToList : text.backTo[only]} onClose={() => setHere(null)} />
    )
  const list = model.list
  if (list === null) return model.error === null ? <PartPending label={text.reading} /> : <ReadFailed error={model.error} />
  // Under a heading that says what they are for, a row says only where the projects' code is.
  const services = servicesOf(list, { what: !columns && only === undefined }).filter(
    (service) => only === undefined || (isService(service.id) && hostsCode(service.id) === (only === 'hosts')),
  )
  const listOf = (label: string, shown: ReadonlyArray<ServiceOption>) => (
    <Connections
      label={label}
      services={shown}
      connections={connectionsOf(list)}
      onConnect={(service) => {
        if (isService(service)) open({ service })
      }}
      onSignInAgain={(connectionId) => {
        const service = connectionsOf(list).find((connection) => connection.id === connectionId)?.service
        if (service !== undefined && isService(service)) open({ service, again: connectionId })
      }}
      onAddServer={(service) => {
        if (isService(service)) open({ service, server: true })
      }}
      onAddWorkspace={(service) => {
        // The same walk as the first: the sign-in picks the workspace, and one already connected is renewed, not doubled.
        if (isService(service)) open({ service })
      }}
      onDisconnect={(connectionId) => void model.disconnect(connectionId)}
    />
  )
  return (
    <div className={s.connections}>
      {columns ? (
        <div className={s.columns}>
          {(
            [
              ['hosts', services.filter((service) => isService(service.id) && hostsCode(service.id))],
              ['trackers', services.filter((service) => isService(service.id) && !hostsCode(service.id))],
            ] as const
          ).map(([kind, shown]) => (
            <section key={kind} className={s.column} aria-labelledby={`connections-${kind}`}>
              <Heading level={3} id={`connections-${kind}`} className={s.columnTitle}>
                {text.columns[kind].title}
              </Heading>
              <p className={s.columnNote}>{text.columns[kind].note}</p>
              {listOf(text.columns[kind].title, shown)}
            </section>
          ))}
        </div>
      ) : (
        listOf(only === undefined ? text.label : text.columns[only].title, services)
      )}
      {model.error !== null && <Problem className={s.error}>{model.error}</Problem>}
    </div>
  )
}

/** A walk in, in place of the list, with the way back to it. */
function ConnectingHere({ connecting, back, onClose }: { connecting: Connecting; back: string; onClose: () => void }) {
  const flow = useConnect({ ...connecting, onClose })
  return (
    <div className={s.here}>
      <LinkButton onClick={onClose}>{back}</LinkButton>
      <ConnectFlow model={flow} align="start" />
    </div>
  )
}
