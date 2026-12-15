import type { HomeWorker } from '@althar/contracts'
import type { WorkerReachTried, WorkerReachView, WorkerReachWay } from '@althar/ui/setup'
import { words as allWords } from '@althar/words'

import type { WorkerReach, WorkerReachFound, WorkerReachResult } from '../../../homes/workers'
import { clock } from '../words/time'

/*
 * A worker that can't reach its home, in words (the kit's `WorkerReachStrip`). A worker calls its home, never the other
 * way round, on the addresses the home gave it, so where Althar can ask it over SSH, what it found decides the words:
 * which of the home's addresses it tried and what came back, its own network and whether it is on Tailscale, and the
 * likelier fix first, said for the two computers as they are (install Tailscale on it where the home has it already; let
 * Althar through the home's firewall where both are on one network and the home doesn't answer). Where it can't be
 * asked, the home's own addresses and the ways a computer reaches it. The same words for Computers, the last step of
 * adding one over SSH, and the code way.
 */

const text = allWords.app.connections.workerReach

/** Installs Tailscale on a Linux computer and signs it in: Tailscale's own script, then its sign-in link. */
export const TAILSCALE = 'curl -fsSL https://tailscale.com/install.sh | sh && sudo tailscale up'

/** The host of a `host:port`, an IPv6 one without its brackets. */
export const hostOf = (address: string) => {
  const at = address.lastIndexOf(':')
  const host = at > 0 && !address.endsWith(']') ? address.slice(0, at) : address
  return host.replace(/^\[|\]$/gu, '')
}

const octets = (host: string) => {
  const parts = host.split('.')
  if (parts.length !== 4) return undefined
  const numbers = parts.map(Number)
  return numbers.every((one, index) => /^\d{1,3}$/u.test(parts[index] ?? '') && one <= 255) ? numbers : undefined
}

/** Tailscale's own range, 100.64.0.0/10: an address there is a computer's on its tailnet. */
export const onTailscale = (host: string) => {
  const ip = octets(host)
  return ip !== undefined && ip[0] === 100 && (ip[1] ?? 0) >= 64 && (ip[1] ?? 0) <= 127
}

/** A local network's own ranges: 10/8, 172.16/12, 192.168/16. */
const local = (host: string) => {
  const ip = octets(host)
  if (ip === undefined) return false
  const [a, b] = ip
  return a === 10 || (a === 172 && (b ?? 0) >= 16 && (b ?? 0) <= 31) || (a === 192 && b === 168)
}

/** A network as people say it, by its address's first three parts: 192.168.1.x. */
const networkOf = (host: string) => `${host.split('.').slice(0, 3).join('.')}.x`

/** What an address of the home is, as the person knows it. */
export const viaOf = (host: string) =>
  onTailscale(host) || host.endsWith('.ts.net')
    ? text.via.tailscale
    : local(host)
      ? text.via.local
      : host.includes(':')
        ? text.via.ipv6
        : host.endsWith('.local') || !host.includes('.')
          ? text.via.name
          : text.via.internet

/** What came back from one of them, in a few words. */
const saidOf = (result: WorkerReachResult, host: string, name: string, own: WorkerReach['own']) => {
  switch (result) {
    case 'answered':
      return text.said.answered
    case 'no-answer':
      return text.said.noAnswer
    case 'refused':
      return text.said.refused
    case 'no-route':
      // An address on Tailscale is out of reach from a computer that isn't on it.
      return onTailscale(host) && !own.tailscale ? text.said.noTailscale(name) : text.said.noRoute
    case 'no-name':
      return text.said.noName
    case 'not-home':
      return text.said.notHome
    case 'rejected':
      return text.said.rejected(name)
    case 'failed':
      return text.said.failed
  }
}

/** Each address it tried, as the strip lists them. */
export const triedOf = (reach: WorkerReach, name: string): ReadonlyArray<WorkerReachTried> =>
  reach.tried.map(({ address, result }) => {
    const host = hostOf(address)
    return { address, via: viaOf(host), said: saidOf(result, host, name, reach.own), answered: result === 'answered' }
  })

/** What is known of the home's own network: its address on Tailscale, and on a local network, from what it gives workers. */
const homeOf = (addresses: ReadonlyArray<string>) => {
  const hosts = addresses.map(hostOf)
  return { tailscale: hosts.find(onTailscale), local: hosts.find((host) => local(host) && !onTailscale(host)) }
}

/** The ways a computer reaches its home, for one Althar can't look at: Tailscale on both, or the home's network. */
export const waysBack = (home: string, addresses: ReadonlyArray<string>, machine = text.theMachine): ReadonlyArray<WorkerReachWay> => {
  const its = homeOf(addresses)
  return [
    {
      title: text.both.title,
      body: its.tailscale === undefined ? text.both.body(home, machine) : text.sameTailnetAs(home, its.tailscale),
      command: TAILSCALE,
    },
    {
      title: text.onHomesNetwork(machine, home),
      ...(its.local === undefined ? {} : { body: text.whereHomeIs(networkOf(its.local), home, its.local) }),
    },
  ]
}

export interface ReachWords {
  /** The worker, as the person knows it. */
  readonly name: string
  /** Its home, as the window names it: This Mac, or the home's own name. */
  readonly home: string
  /** Where the home asks workers to reach it now, `host:port`, as it says; none where it can't. */
  readonly addresses?: ReadonlyArray<string> | undefined
}

/** The way through on Tailscale that fits the two computers as they are: on it, or not, each. */
const tailscaleWay = (reach: WorkerReach, { name, home, addresses }: ReachWords): WorkerReachWay => {
  const homeTailscale =
    homeOf(reach.tried.map((one) => one.address)).tailscale ?? (addresses === undefined ? undefined : homeOf(addresses).tailscale)
  return reach.own.tailscale && homeTailscale !== undefined
    ? {
        title: text.sameTailnet.title,
        body: text.sameTailnet.body(name, home, homeTailscale),
      }
    : reach.own.tailscale
      ? { title: text.homeToo.title(home), body: text.homeToo.body(name) }
      : homeTailscale !== undefined
        ? {
            title: text.installTailscale(name),
            body: text.sameTailnetAs(home, homeTailscale),
            command: TAILSCALE,
          }
        : {
            title: text.both.title,
            body: text.both.body(home, name),
            command: TAILSCALE,
          }
}

/** Whether what it found has it reaching its home: one address answered, so it connects in a moment. */
export const reaches = (reach: WorkerReach) => reach.tried.some((one) => one.result === 'answered')

/**
 * What a worker found of its way back, as the strip says it: why, and the likelier fix first. `never`: it has never
 * connected, said in its title; else it can't reach its home now.
 */
export const reachViewOf = (reach: WorkerReach, words: ReachWords, never = false): WorkerReachView => {
  const { name, home, addresses } = words
  const tried = triedOf(reach, name)
  if (reaches(reach)) return { title: text.reaches.title(name, home), line: text.reaches.line, tone: 'waiting', ways: [], tried }
  const title = never ? text.neverReached(name, home) : text.cantReach(name, home)
  // The home as the worker was given it, and as it is now.
  const given = homeOf(reach.tried.map((one) => one.address))
  const now = addresses === undefined ? undefined : homeOf(addresses)
  const rejected = reach.tried.find((one) => one.result === 'rejected')
  if (rejected !== undefined)
    return {
      title,
      line: text.rejected.line(home, hostOf(rejected.address), name, rejected.detail),
      ways: [
        {
          title: text.rejected.title(name),
          body: text.rejected.body(home, name),
        },
      ],
      tried,
    }
  const elsewhere = reach.tried.find((one) => one.result === 'not-home')
  if (elsewhere !== undefined && !reach.tried.some((one) => one.result === 'refused'))
    return {
      title,
      line: text.somethingElse.line(home, hostOf(elsewhere.address), name),
      ways: [
        tailscaleWay(reach, words),
        {
          title: text.somethingElse.title(home),
          body: text.somethingElse.body(home, name),
        },
      ],
      tried,
    }
  if (reach.tried.some((one) => one.result === 'refused'))
    return {
      title,
      line: text.notTaking.line(home),
      ways: [{ title: text.notTaking.title(home), body: text.notTaking.body }],
      tried,
    }
  const ownLocal = reach.own.addresses.find((host) => local(host) && !onTailscale(host))
  const sameNetwork = ownLocal !== undefined && given.local !== undefined && networkOf(ownLocal) === networkOf(given.local)
  // Moved: the home isn't at the local address it gave the worker any more, as a laptop that changed networks isn't.
  const moved = given.local !== undefined && now?.local !== undefined && now.local !== given.local ? now.local : undefined
  const tailscale = tailscaleWay(reach, words)
  const where = ownLocal === undefined ? '' : networkOf(ownLocal)
  if (moved !== undefined)
    return {
      title,
      line: text.moved.line(home, given.local ?? '', moved),
      ways: [tailscale, { title: text.moved.title(home, networkOf(given.local ?? moved)), body: text.moved.body(name) }],
      tried,
    }
  if (sameNetwork)
    return {
      title,
      line: text.firewall.line(home, where),
      ways: [
        {
          title: text.firewall.title(home),
          body: text.firewall.body(home),
        },
        tailscale,
      ],
      tried,
    }
  return {
    title,
    line: where === '' ? text.noLocalNetwork(reach.own.tailscale) : text.anotherNetwork(where, reach.own.tailscale),
    ways: [
      tailscale,
      {
        title: text.orOnHomesNetwork(home),
        ...(given.local === undefined ? {} : { body: text.whereHomeIs(networkOf(given.local), home, given.local) }),
      },
    ],
    tried,
  }
}

/**
 * Why a worker isn't connected, as the strip at the head of its view says it, from what it found where Althar could ask
 * it, else from what the home knows: that it never connected, or since when it has been offline.
 */
export const awayViewOf = (
  words: ReachWords,
  { never, since, found, checking, checkedAt, behind }: AwayFacts,
  now: Date = new Date(),
): WorkerReachView => {
  const note = checkedAt === undefined ? {} : { note: text.checkedAt(clock(checkedAt, now)) }
  const asked = checking === true ? { checking: true } : {}
  // Turned away for its release: it reaches its home, which says why; only another home's having it since says more.
  if (behind !== undefined && found?.kind !== 'elsewhere') return { ...behindViewOf(words, behind), ...note, ...asked }
  if (found?.kind === 'reach') return { ...reachViewOf(found.reach, words, never), ...note, ...asked }
  const ways = waysBack(words.home, words.addresses ?? [], words.name)
  if (found?.kind === 'elsewhere')
    return {
      title: text.elsewhere.title(words.name),
      line: text.elsewhere.line(words.home),
      ways: [{ title: text.elsewhere.remove(words.name), body: text.elsewhere.keeps(words.home) }],
      ...note,
      ...asked,
    }
  if (found?.kind === 'off')
    return {
      title: text.off.title(words.name),
      line: text.off.line,
      ways,
      ...note,
      ...asked,
    }
  const unsaid = found?.kind === 'unknown'
  return never
    ? {
        title: text.notConnected.never(words.name, words.home),
        line: text.notConnected.neverLine(words.home, unsaid),
        tone: 'waiting',
        ways,
        ...asked,
      }
    : {
        title: since === undefined ? text.notConnected.offline(words.name) : text.notConnected.offlineSince(words.name, clock(since, now)),
        line: text.notConnected.offlineLine(words.home, unsaid),
        tone: 'waiting',
        ways,
        ...asked,
      }
}

/** What is known of why a worker isn't connected: from the home, and from asking it over SSH. */
export interface AwayFacts {
  /** It has never connected to this home. */
  readonly never: boolean
  /** When it left, ISO 8601, where the home says. */
  readonly since?: string | undefined
  /** What asking it over SSH came to, where it was asked. */
  readonly found?: WorkerReachFound | undefined
  readonly checking?: boolean | undefined
  /** When it was last asked, ISO 8601. */
  readonly checkedAt?: string | undefined
  /** Its home turns it away for the Althar it runs: the one of the two to update, where the home says. */
  readonly behind?: 'worker' | 'home' | undefined
}

/**
 * The facts the home gives of a worker that isn't connected: whether it ever has, since when it hasn't, and which of the
 * two to update where it turned the worker away for its release, where it names one this window knows.
 */
export const awayFactsOf = (worker: Pick<HomeWorker, 'seen' | 'behind'>): Pick<AwayFacts, 'never' | 'since' | 'behind'> => ({
  never: worker.seen === null,
  ...(worker.seen?.leftAt === undefined ? {} : { since: worker.seen.leftAt }),
  ...(worker.behind === undefined || worker.behind === 'unknown' ? {} : { behind: worker.behind }),
})

/** One its home turns away for the Althar it runs, by which of the two to update: what, and the update that lets it in. */
const behindViewOf = ({ name, home }: ReachWords, behind: 'worker' | 'home'): WorkerReachView => {
  const { worker, home: its } = text.behind
  return behind === 'worker'
    ? {
        title: worker.title(name),
        line: worker.line(home),
        tone: 'failed',
        ways: [{ title: worker.way(name), body: worker.body }],
      }
    : {
        title: its.title(home),
        line: its.line(name, home),
        tone: 'failed',
        ways: [{ title: its.way(home), body: its.body(name) }],
      }
}

/** The line under Never connected or Offline, on its row: why in a few words, or since when. */
export const awayLineOf = (home: string, { never, since, found, behind }: AwayFacts, now: Date = new Date()): string | undefined => {
  if (found?.kind === 'elsewhere') return text.row.elsewhere
  if (behind !== undefined) {
    const update = behind === 'worker' ? text.row.updateWorker : text.row.updateHome(home)
    return since === undefined ? update : text.row.sinceThen(clock(since, now), update)
  }
  const cant = found?.kind === 'reach' && !reaches(found.reach)
  if (never) return cant ? text.row.cantReach(home) : text.row.never(home)
  if (since === undefined) return cant ? text.row.cantReach(home) : undefined
  return cant ? text.row.sinceThen(clock(since, now), text.row.cantReach(home)) : text.row.since(clock(since, now))
}

/** The code's way, once nothing has used it in a while: the ways a machine reaches its home, quiet, as nothing is known wrong. */
export const codeWaitedOf = (home: string, addresses: ReadonlyArray<string>): WorkerReachView => ({
  title: text.codeWaited.title,
  line: text.codeWaited.line(home),
  tone: 'waiting',
  ways: waysBack(home, addresses),
})

/**
 * One that reaches its home, its home taking its certificate, yet hasn't connected a while after: its service, most
 * likely, isn't running, or can't start. What it says there, and starting it again.
 */
export const unconnectedViewOf = ({ name, home }: ReachWords): WorkerReachView => ({
  title: text.unconnected.title(name, home),
  line: text.unconnected.line(home),
  ways: [
    {
      title: text.unconnected.see,
      body: text.unconnected.on(name),
      command: 'journalctl --user -u althar-worker.service -n 30 --no-pager',
    },
    { title: text.unconnected.restart, body: text.unconnected.on(name), command: 'systemctl --user restart althar-worker.service' },
  ],
})

/** A worker a code added that joined its home but hasn't connected: its worker port, not its enrollment's, is blocked. */
export const joinedViewOf = ({ name, home, addresses }: ReachWords): WorkerReachView => {
  const port = addresses?.[0] === undefined ? undefined : addresses[0].slice(addresses[0].lastIndexOf(':') + 1)
  return {
    title: text.joined.title(name, home),
    line: text.joined.line,
    ways: [
      {
        title: text.joined.port(home),
        body: text.joined.portBody(home, port),
      },
      ...waysBack(home, addresses ?? [], name).slice(0, 1),
      {
        title: text.joined.again,
        body: text.joined.againBody(home),
      },
    ],
  }
}
