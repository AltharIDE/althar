import type { WorkspaceWorker } from '@althar/contracts'
import type { WorkerReachTried, WorkerReachView, WorkerReachWay } from '@althar/ui/setup'
import { words as allWords } from '@althar/words'

import type { WorkerReach, WorkerReachFound, WorkerReachResult } from '../../../workspaces/workers'
import { clock } from '../words/time'

/*
 * A worker that can't reach its workspace, in words (the kit's `WorkerReachStrip`). A worker calls its workspace, never the other
 * way round, on the addresses the workspace gave it, so where Althar can ask it over SSH, what it found decides the words:
 * which of the workspace's addresses it tried and what came back, its own network and whether it is on Tailscale, and the
 * likelier fix first, said for the two computers as they are (install Tailscale on it where the workspace has it already; let
 * Althar through the workspace's firewall where both are on one network and the workspace doesn't answer). Where it can't be
 * asked, the workspace's own addresses and the ways a computer reaches it. The same words for Computers, the last step of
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

/** What an address of the workspace is, as the person knows it. */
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
      return text.said.notInWorkspace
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

/** What is known of the workspace's own network: its address on Tailscale, and on a local network, from what it gives workers. */
const homeOf = (addresses: ReadonlyArray<string>) => {
  const hosts = addresses.map(hostOf)
  return { tailscale: hosts.find(onTailscale), local: hosts.find((host) => local(host) && !onTailscale(host)) }
}

/** The ways a computer reaches its workspace, for one Althar can't look at: Tailscale on both, or the workspace's network. */
export const waysBack = (workspace: string, addresses: ReadonlyArray<string>, machine = text.theMachine): ReadonlyArray<WorkerReachWay> => {
  const its = homeOf(addresses)
  return [
    {
      title: text.both.title,
      body: its.tailscale === undefined ? text.both.body(workspace, machine) : text.sameTailnetAs(workspace, its.tailscale),
      command: TAILSCALE,
    },
    {
      title: text.onWorkspacesNetwork(machine, workspace),
      ...(its.local === undefined ? {} : { body: text.whereWorkspaceIs(networkOf(its.local), workspace, its.local) }),
    },
  ]
}

export interface ReachWords {
  /** The worker, as the person knows it. */
  readonly name: string
  /** Its workspace, as the window names it: This Mac, or the workspace's own name. */
  readonly workspace: string
  /** Where the workspace asks workers to reach it now, `host:port`, as it says; none where it can't. */
  readonly addresses?: ReadonlyArray<string> | undefined
}

/** The way through on Tailscale that fits the two computers as they are: on it, or not, each. */
const tailscaleWay = (reach: WorkerReach, { name, workspace, addresses }: ReachWords): WorkerReachWay => {
  const workspaceTailscale =
    homeOf(reach.tried.map((one) => one.address)).tailscale ?? (addresses === undefined ? undefined : homeOf(addresses).tailscale)
  return reach.own.tailscale && workspaceTailscale !== undefined
    ? {
        title: text.sameTailnet.title,
        body: text.sameTailnet.body(name, workspace, workspaceTailscale),
      }
    : reach.own.tailscale
      ? { title: text.workspaceToo.title(workspace), body: text.workspaceToo.body(name) }
      : workspaceTailscale !== undefined
        ? {
            title: text.installTailscale(name),
            body: text.sameTailnetAs(workspace, workspaceTailscale),
            command: TAILSCALE,
          }
        : {
            title: text.both.title,
            body: text.both.body(workspace, name),
            command: TAILSCALE,
          }
}

/** Whether what it found has it reaching its workspace: one address answered, so it connects in a moment. */
export const reaches = (reach: WorkerReach) => reach.tried.some((one) => one.result === 'answered')

/**
 * What a worker found of its way back, as the strip says it: why, and the likelier fix first. `never`: it has never
 * connected, said in its title; else it can't reach its workspace now.
 */
export const reachViewOf = (reach: WorkerReach, words: ReachWords, never = false): WorkerReachView => {
  const { name, workspace, addresses } = words
  const tried = triedOf(reach, name)
  if (reaches(reach)) return { title: text.reaches.title(name, workspace), line: text.reaches.line, tone: 'waiting', ways: [], tried }
  const title = never ? text.neverReached(name, workspace) : text.cantReach(name, workspace)
  // The workspace as the worker was given it, and as it is now.
  const given = homeOf(reach.tried.map((one) => one.address))
  const now = addresses === undefined ? undefined : homeOf(addresses)
  const rejected = reach.tried.find((one) => one.result === 'rejected')
  if (rejected !== undefined)
    return {
      title,
      line: text.rejected.line(workspace, hostOf(rejected.address), name, rejected.detail),
      ways: [
        {
          title: text.rejected.title(name),
          body: text.rejected.body(workspace, name),
        },
      ],
      tried,
    }
  const elsewhere = reach.tried.find((one) => one.result === 'not-home')
  if (elsewhere !== undefined && !reach.tried.some((one) => one.result === 'refused'))
    return {
      title,
      line: text.somethingElse.line(workspace, hostOf(elsewhere.address), name),
      ways: [
        tailscaleWay(reach, words),
        {
          title: text.somethingElse.title(workspace),
          body: text.somethingElse.body(workspace, name),
        },
      ],
      tried,
    }
  if (reach.tried.some((one) => one.result === 'refused'))
    return {
      title,
      line: text.notTaking.line(workspace),
      ways: [{ title: text.notTaking.title(workspace), body: text.notTaking.body }],
      tried,
    }
  const ownLocal = reach.own.addresses.find((host) => local(host) && !onTailscale(host))
  const sameNetwork = ownLocal !== undefined && given.local !== undefined && networkOf(ownLocal) === networkOf(given.local)
  // Moved: the workspace isn't at the local address it gave the worker any more, as a laptop that changed networks isn't.
  const moved = given.local !== undefined && now?.local !== undefined && now.local !== given.local ? now.local : undefined
  const tailscale = tailscaleWay(reach, words)
  const where = ownLocal === undefined ? '' : networkOf(ownLocal)
  if (moved !== undefined)
    return {
      title,
      line: text.moved.line(workspace, given.local ?? '', moved),
      ways: [tailscale, { title: text.moved.title(workspace, networkOf(given.local ?? moved)), body: text.moved.body(name) }],
      tried,
    }
  if (sameNetwork)
    return {
      title,
      line: text.firewall.line(workspace, where),
      ways: [
        {
          title: text.firewall.title(workspace),
          body: text.firewall.body(workspace),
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
        title: text.orOnWorkspacesNetwork(workspace),
        ...(given.local === undefined ? {} : { body: text.whereWorkspaceIs(networkOf(given.local), workspace, given.local) }),
      },
    ],
    tried,
  }
}

/**
 * Why a worker isn't connected, as the strip at the head of its view says it, from what it found where Althar could ask
 * it, else from what the workspace knows: that it never connected, or since when it has been offline.
 */
export const awayViewOf = (
  words: ReachWords,
  { never, since, found, checking, checkedAt, behind }: AwayFacts,
  now: Date = new Date(),
): WorkerReachView => {
  const note = checkedAt === undefined ? {} : { note: text.checkedAt(clock(checkedAt, now)) }
  const asked = checking === true ? { checking: true } : {}
  // Turned away for its release: it reaches its workspace, which says why; only another workspace's having it since says more.
  if (behind !== undefined && found?.kind !== 'elsewhere') return { ...behindViewOf(words, behind), ...note, ...asked }
  if (found?.kind === 'reach') return { ...reachViewOf(found.reach, words, never), ...note, ...asked }
  const ways = waysBack(words.workspace, words.addresses ?? [], words.name)
  if (found?.kind === 'elsewhere')
    return {
      title: text.elsewhere.title(words.name),
      line: text.elsewhere.line(words.workspace),
      ways: [{ title: text.elsewhere.remove(words.name), body: text.elsewhere.keeps(words.workspace) }],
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
        title: text.notConnected.never(words.name, words.workspace),
        line: text.notConnected.neverLine(words.workspace, unsaid),
        tone: 'waiting',
        ways,
        ...asked,
      }
    : {
        title: since === undefined ? text.notConnected.offline(words.name) : text.notConnected.offlineSince(words.name, clock(since, now)),
        line: text.notConnected.offlineLine(words.workspace, unsaid),
        tone: 'waiting',
        ways,
        ...asked,
      }
}

/** What is known of why a worker isn't connected: from the workspace, and from asking it over SSH. */
export interface AwayFacts {
  /** It has never connected to this workspace. */
  readonly never: boolean
  /** When it left, ISO 8601, where the workspace says. */
  readonly since?: string | undefined
  /** What asking it over SSH came to, where it was asked. */
  readonly found?: WorkerReachFound | undefined
  readonly checking?: boolean | undefined
  /** When it was last asked, ISO 8601. */
  readonly checkedAt?: string | undefined
  /** Its workspace turns it away for the Althar it runs: the one of the two to update, where the workspace says. */
  readonly behind?: 'worker' | 'workspace' | undefined
}

/**
 * The facts the workspace gives of a worker that isn't connected: whether it ever has, since when it hasn't, and which of the
 * two to update where it turned the worker away for its release, where it names one this window knows.
 */
export const awayFactsOf = (worker: Pick<WorkspaceWorker, 'seen' | 'behind'>): Pick<AwayFacts, 'never' | 'since' | 'behind'> => ({
  never: worker.seen === null,
  ...(worker.seen?.leftAt === undefined ? {} : { since: worker.seen.leftAt }),
  ...(worker.behind === undefined || worker.behind === 'unknown' ? {} : { behind: worker.behind }),
})

/** One its workspace turns away for the Althar it runs, by which of the two to update: what, and the update that lets it in. */
const behindViewOf = ({ name, workspace }: ReachWords, behind: 'worker' | 'workspace'): WorkerReachView => {
  const { worker, workspace: its } = text.behind
  return behind === 'worker'
    ? {
        title: worker.title(name),
        line: worker.line(workspace),
        tone: 'failed',
        ways: [{ title: worker.way(name), body: worker.body }],
      }
    : {
        title: its.title(workspace),
        line: its.line(name, workspace),
        tone: 'failed',
        ways: [{ title: its.way(workspace), body: its.body(name) }],
      }
}

/** The line under Never connected or Offline, on its row: why in a few words, or since when. */
export const awayLineOf = (workspace: string, { never, since, found, behind }: AwayFacts, now: Date = new Date()): string | undefined => {
  if (found?.kind === 'elsewhere') return text.row.elsewhere
  if (behind !== undefined) {
    const update = behind === 'worker' ? text.row.updateWorker : text.row.updateWorkspace(workspace)
    return since === undefined ? update : text.row.sinceThen(clock(since, now), update)
  }
  const cant = found?.kind === 'reach' && !reaches(found.reach)
  if (never) return cant ? text.row.cantReach(workspace) : text.row.never(workspace)
  if (since === undefined) return cant ? text.row.cantReach(workspace) : undefined
  return cant ? text.row.sinceThen(clock(since, now), text.row.cantReach(workspace)) : text.row.since(clock(since, now))
}

/** The code's way, once nothing has used it in a while: the ways a machine reaches its workspace, quiet, as nothing is known wrong. */
export const codeWaitedOf = (workspace: string, addresses: ReadonlyArray<string>): WorkerReachView => ({
  title: text.codeWaited.title,
  line: text.codeWaited.line(workspace),
  tone: 'waiting',
  ways: waysBack(workspace, addresses),
})

/**
 * One that reaches its workspace, its workspace taking its certificate, yet hasn't connected a while after: its service, most
 * likely, isn't running, or can't start. What it says there, and starting it again.
 */
export const unconnectedViewOf = ({ name, workspace }: ReachWords): WorkerReachView => ({
  title: text.unconnected.title(name, workspace),
  line: text.unconnected.line(workspace),
  ways: [
    {
      title: text.unconnected.see,
      body: text.unconnected.on(name),
      command: 'journalctl --user -u althar-worker.service -n 30 --no-pager',
    },
    { title: text.unconnected.restart, body: text.unconnected.on(name), command: 'systemctl --user restart althar-worker.service' },
  ],
})

/** A worker a code added that joined its workspace but hasn't connected: its worker port, not its enrollment's, is blocked. */
export const joinedViewOf = ({ name, workspace, addresses }: ReachWords): WorkerReachView => {
  const port = addresses?.[0] === undefined ? undefined : addresses[0].slice(addresses[0].lastIndexOf(':') + 1)
  return {
    title: text.joined.title(name, workspace),
    line: text.joined.line,
    ways: [
      {
        title: text.joined.port(workspace),
        body: text.joined.portBody(workspace, port),
      },
      ...waysBack(workspace, addresses ?? [], name).slice(0, 1),
      {
        title: text.joined.again,
        body: text.joined.againBody(workspace),
      },
    ],
  }
}
