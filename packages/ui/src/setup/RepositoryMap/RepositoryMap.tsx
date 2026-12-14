import { useEffect, useId, useRef, useState } from 'react'

import { device } from '../../foundations/device'
import type { Brand } from '../../foundations/brands/brands'
import { Icon } from '../../foundations/Icon/Icon'
import { BrandMark } from '../../foundations/Marks/Marks'
import { ChangeTarget, HostReach, unreachable } from '../../foundations/vocabulary'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Button } from '../../primitives/Button/Button'
import { Path } from '../../primitives/Path/Path'
import { Spinner } from '../../primitives/Spinner/Spinner'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import s from './RepositoryMap.module.css'

/*
 * Where a project's repositories are, and where their work goes, as modules: the folders on this device down the left,
 * each a card with a round picture that opens the repository's own page, fanning into the code hosts their work is
 * pushed to on the right, each host at the middle of its own. Folders are grouped by their host, so no two wires
 * cross; those whose work stays here come last, with no wire. A host Althar isn't connected to has its wires dashed and
 * the way to connect it, or to sign in again, on its card. A folder being read waits at the foot until its
 * repositories are known. The cards are all one height, so the wires are drawn from where they are, not measured.
 */

/** One of the project's repositories, as this device has it. */
export interface MapRepository {
  id: string
  name: string
  /** Where it is on this device, as the person reads it: ~/code/kestrel-app. Without it, it isn't on this device. */
  where?: string
  /** Where its work goes: the host, by its id among the hosts, and its path there. Without it, the work stays here. */
  remote?: { host: string; path: string }
  /**
   * The fork it is: the repository it forks, on the same host, by its path there, where its changes go, and whether its
   * host says the person can push to the repository it forks. Said for a screen reader as the wire draws it.
   */
  fork?: { upstream: string; target: ChangeTarget; canPush?: boolean }
}

/** A code host the repositories' work goes to. */
export interface MapHost {
  id: string
  /** GitHub; or a host Althar doesn't know, by its address. */
  name: string
  brand?: Brand
  /** A company's own server, by its address, where the name alone would say the hosted service. */
  instance?: string
  reach: HostReach
  /** Who Althar is signed in as there. */
  account?: string
}

/** A folder being read, before the repositories in it are known. */
export interface ReadingFolder {
  id: string
  name: string
  where: string
}

export interface RepositoryMapText {
  /** The folders' list, for a screen reader. */
  here: string
  /** Where one is, when it isn't on this device. */
  elsewhere: string
  reading: string
  reach: {
    connected: (account: string | undefined) => string
    notConnected: string
    signInAgain: string
    unknown: string
  }
  /** On a host's card, and named for the host for a screen reader. */
  connect: string
  connectLabel: (host: string) => string
  signInAgain: string
  signInAgainLabel: (host: string) => string
  /** Where a repository's work goes, said on its card for a screen reader, as the wires draw it. */
  goes: (path: string, host: string) => string
  forkGoes: (fork: string, pullRequests: string, host: string) => string
  staysHere: string
}

export const repositoryMapText: RepositoryMapText = {
  here: `On ${device.this}`,
  elsewhere: `Not on ${device.this}`,
  reading: 'Reading…',
  reach: {
    connected: (account) => (account === undefined ? 'Connected' : `Connected as ${account}`),
    notConnected: 'Not connected',
    signInAgain: 'Its sign-in stopped working',
    unknown: 'Not a host Althar connects to',
  },
  connect: 'Connect',
  connectLabel: (host) => `Connect ${host}`,
  signInAgain: 'Sign in again',
  signInAgainLabel: (host) => `Sign in to ${host} again`,
  goes: (path, host) => `Its work goes to ${path} on ${host}.`,
  forkGoes: (fork, pullRequests, host) => `It pushes to ${fork} on ${host}, and its pull requests open on ${pullRequests}.`,
  staysHere: `Its work stays on ${device.this}.`,
}

export type RepositoryMapProps = RootProps<
  'div',
  {
    repositories: readonly MapRepository[]
    hosts: readonly MapHost[]
    /** Folders being read, waiting under the repositories. */
    reading?: readonly ReadingFolder[]
    /** Opens a repository's own page. Without it, a folder's card is only said. */
    onOpen?: (id: string) => void
    /** Connects a host, or signs in to it again. Without it, there is no way to here. */
    onConnect?: (host: string) => void
    /** A repository whose card takes the focus as the map is drawn: the one whose page the person came back from. */
    focused?: string
    text?: Partial<RepositoryMapText>
  }
>

/** A folder's card, and the gap under it. */
const MODULE = 54
const GAP = 8
const ROW = MODULE + GAP
/** A host's card, a little taller than a folder's. */
const HOST = 64
/** The wires' width, between the two columns. */
const WIRES = 104
/** How far in from the wires' ends their ends are drawn, so a dot isn't cut in half. */
const END = 4

/** A host's words under its name: who Althar is there, or that it isn't. */
const reachWords = (host: MapHost, t: RepositoryMapText) => {
  switch (host.reach) {
    case HostReach.Connected:
      return t.reach.connected(host.account)
    case HostReach.NotConnected:
      return t.reach.notConnected
    case HostReach.SignInAgain:
      return t.reach.signInAgain
    case HostReach.Unknown:
      return t.reach.unknown
    default:
      return unreachable(host.reach)
  }
}

/** Where a repository's work goes, in words, for those who can't see the wires. */
const goesWords = (repository: MapRepository, hostOf: (id: string) => MapHost | undefined, t: RepositoryMapText) => {
  const { remote, fork } = repository
  if (remote === undefined) return t.staysHere
  const host = hostOf(remote.host)?.name ?? remote.host
  if (fork === undefined) return t.goes(remote.path, host)
  const upstreamBranches = fork.target === ChangeTarget.UpstreamBranch && fork.canPush !== false
  return t.forkGoes(upstreamBranches ? fork.upstream : remote.path, fork.target === ChangeTarget.Fork ? remote.path : fork.upstream, host)
}

/** Where each host's card sits: at the middle of its folders, and never over the one above it. */
const hostTops = (wanted: readonly number[]) => {
  let floor = 0
  return wanted.map((want) => {
    const top = Math.max(0, want, floor)
    floor = top + HOST + GAP
    return top
  })
}

export function RepositoryMap({
  repositories,
  hosts,
  reading = [],
  onOpen,
  onConnect,
  focused,
  text,
  className,
  ...rest
}: RepositoryMapProps) {
  const t = { ...repositoryMapText, ...text }
  const ids = useId()
  // The folder pointed at or focused, where it opens: its wire is lit, to its host.
  const [lit, setLit] = useState<string | null>(null)
  // The cards on the map, and those that weren't on it before they last changed: they arrive, as a clone or a folder added does.
  const shownIds = [...repositories.map((one) => one.id), ...reading.map((one) => one.id)]
  const drawnKey = shownIds.join('\n')
  const [onMap, setOnMap] = useState(() => ({ key: drawnKey, ids: new Set(shownIds), arrived: new Set<string>() }))
  if (onMap.key !== drawnKey)
    setOnMap({ key: drawnKey, ids: new Set(shownIds), arrived: new Set(shownIds.filter((id) => !onMap.ids.has(id))) })
  const arrives = (id: string) => onMap.arrived.has(id)

  const hostOf = (id: string) => hosts.find((host) => host.id === id)
  // By the host each goes to, in the order the hosts come, so their wires don't cross; those that stay here last.
  const groups = hosts.flatMap((host) => {
    const theirs = repositories.filter((repository) => repository.remote?.host === host.id)
    return theirs.length === 0 ? [] : [{ host, repositories: theirs }]
  })
  const placed = new Set(groups.flatMap((group) => group.repositories.map((one) => one.id)))
  const ordered = [...groups.flatMap((group) => group.repositories), ...repositories.filter((one) => !placed.has(one.id))]
  const middle = (index: number) => index * ROW + MODULE / 2
  const tops = hostTops(
    groups.map((group) => {
      const at = group.repositories.map((one) => middle(ordered.indexOf(one)))
      return at.reduce((sum, y) => sum + y, 0) / at.length - HOST / 2
    }),
  )
  const cards = ordered.length + reading.length
  const height = Math.max(cards * ROW - GAP, ...tops.map((top) => top + HOST), 0)

  // Back from a repository's page, its card has the focus again.
  const here = useRef<HTMLUListElement>(null)
  useEffect(() => {
    if (focused === undefined) return
    const cards = here.current?.querySelectorAll<HTMLElement>('[data-repository]') ?? []
    ;[...cards].find((card) => card.dataset.repository === focused)?.focus()
  }, [focused])

  return (
    <div className={cx(s.map, groups.length === 0 && s.alone, className)} style={{ height }} {...rest}>
      <ul ref={here} className={s.here} aria-label={t.here}>
        {ordered.map((repository) => {
          const goesId = `${ids}-${repository.id}`
          const inner = (
            <>
              <span className={s.disc} aria-hidden="true">
                <Icon name="folder" size={14} />
              </span>
              <span className={s.words}>
                <span className={s.name}>{repository.name}</span>
                <span className={cx(s.line, repository.where === undefined && s.away)}>
                  {repository.where === undefined ? t.elsewhere : <Path path={repository.where} />}
                </span>
              </span>
              {onOpen !== undefined && <Icon name="chevron" size={12} className={s.go} />}
            </>
          )
          return (
            <li key={repository.id} className={cx(s.slot, arrives(repository.id) && s.arrives)}>
              {onOpen === undefined ? (
                <div className={s.module} aria-describedby={goesId}>
                  {inner}
                </div>
              ) : (
                <button
                  type="button"
                  className={cx(s.module, s.opens)}
                  data-repository={repository.id}
                  aria-describedby={goesId}
                  onClick={() => onOpen(repository.id)}
                  onPointerEnter={() => setLit(repository.id)}
                  onPointerLeave={() => setLit(null)}
                  onFocus={() => setLit(repository.id)}
                  onBlur={() => setLit(null)}
                >
                  {inner}
                </button>
              )}
              {/* What the wires draw, said: where its work goes. */}
              <VisuallyHidden id={goesId}>{goesWords(repository, hostOf, t)}</VisuallyHidden>
            </li>
          )
        })}
        {reading.map((folder) => (
          <li key={folder.id} className={cx(s.slot, arrives(folder.id) && s.arrives)} aria-busy="true">
            <div className={cx(s.module, s.reading)}>
              <span className={s.disc} aria-hidden="true">
                <Spinner size="small" tone="onFill" />
              </span>
              <span className={s.words}>
                <span className={s.name}>{folder.name}</span>
                <span className={s.line}>
                  <Path path={folder.where} />
                </span>
              </span>
              <span className={s.readingNote}>{t.reading}</span>
            </div>
          </li>
        ))}
      </ul>

      {groups.length > 0 && (
        <>
          <svg className={s.wires} width={WIRES} height={height} viewBox={`0 0 ${WIRES} ${height}`} aria-hidden="true">
            {groups.flatMap((group, at) => {
              const to = (tops[at] ?? 0) + HOST / 2
              const dashed = group.host.reach !== HostReach.Connected
              return group.repositories.map((repository) => {
                const from = middle(ordered.indexOf(repository))
                const d = `M ${END} ${from} C ${WIRES / 2} ${from}, ${WIRES / 2} ${to}, ${WIRES - END} ${to}`
                return (
                  <g
                    key={repository.id}
                    className={cx(s.wire, dashed && s.dashed, arrives(repository.id) && s.fresh)}
                    data-lit={lit === repository.id || undefined}
                  >
                    <path d={d} />
                    {/* Lit over it, fading in: only its opacity moves. */}
                    <path d={d} className={s.litPath} />
                    <circle cx={END} cy={from} r={3} />
                  </g>
                )
              })
            })}
            {groups.map((group, at) => (
              <circle
                key={group.host.id}
                cx={WIRES - END}
                cy={(tops[at] ?? 0) + HOST / 2}
                r={3}
                className={cx(s.wireEnd, group.host.reach !== HostReach.Connected && s.dashed)}
              />
            ))}
          </svg>
          <div className={s.there}>
            {groups.map((group, at) => (
              <HostCard
                key={group.host.id}
                host={group.host}
                top={tops[at] ?? 0}
                t={t}
                {...(onConnect === undefined ? {} : { onConnect })}
              />
            ))}
          </div>
        </>
      )}
    </div>
  )
}

/** A host, by its mark and name, saying who Althar is there, with the way to connect it or sign in again where it isn't. */
function HostCard({ host, top, t, onConnect }: { host: MapHost; top: number; t: RepositoryMapText; onConnect?: (host: string) => void }) {
  const nameId = useId()
  const away = host.reach === HostReach.NotConnected || host.reach === HostReach.SignInAgain
  return (
    <section aria-labelledby={nameId} className={s.host} style={{ top }}>
      <span className={s.hostDisc} aria-hidden="true">
        {host.brand === undefined ? <Icon name="globe" size={16} /> : <BrandMark brand={host.brand} size={18} />}
      </span>
      <span className={s.words}>
        <span className={s.name}>
          <span id={nameId}>{host.name}</span>
          {host.instance !== undefined && <span className={s.instance}>{host.instance}</span>}
        </span>
        <span className={cx(s.reach, host.reach === HostReach.SignInAgain && s.yours)}>{reachWords(host, t)}</span>
      </span>
      {away && onConnect !== undefined && (
        // Signing in again waits on the person, in violet, as it does everywhere; connecting one is theirs to choose.
        <Button
          size="small"
          variant={host.reach === HostReach.SignInAgain ? 'signal' : 'quiet'}
          aria-label={host.reach === HostReach.SignInAgain ? t.signInAgainLabel(host.name) : t.connectLabel(host.name)}
          onClick={() => onConnect(host.id)}
        >
          {host.reach === HostReach.SignInAgain ? t.signInAgain : t.connect}
        </Button>
      )}
    </section>
  )
}
