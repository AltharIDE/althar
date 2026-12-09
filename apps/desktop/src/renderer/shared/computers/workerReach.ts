import type { WorkspaceWorker } from '@althar/contracts'
import type { WorkerReachTried, WorkerReachView, WorkerReachWay } from '@althar/ui/setup'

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
    ? 'Tailscale'
    : local(host)
      ? 'Local network'
      : host.includes(':')
        ? 'IPv6'
        : host.endsWith('.local') || !host.includes('.')
          ? 'Its name'
          : 'Internet'

/** What came back from one of them, in a few words. */
const saidOf = (result: WorkerReachResult, host: string, name: string, own: WorkerReach['own']) => {
  switch (result) {
    case 'answered':
      return 'Answered'
    case 'no-answer':
      return 'No answer'
    case 'refused':
      return 'Refused'
    case 'no-route':
      // An address on Tailscale is out of reach from a computer that isn't on it.
      return onTailscale(host) && !own.tailscale ? `${name} isn’t on Tailscale` : 'No way there'
    case 'no-name':
      return 'Name not found'
    case 'not-home':
      return 'Something else answers'
    case 'rejected':
      return `Refused ${name}`
    case 'failed':
      return 'Couldn’t try'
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
export const waysBack = (workspace: string, addresses: ReadonlyArray<string>, machine = 'the machine'): ReadonlyArray<WorkerReachWay> => {
  const its = homeOf(addresses)
  return [
    {
      title: 'Run Tailscale on both',
      body:
        its.tailscale === undefined
          ? `On ${workspace} and on ${machine}, signed in to the same tailnet. On ${machine}:`
          : `Signed in to the same tailnet as ${workspace}, which is on it already, at ${its.tailscale}.`,
      command: TAILSCALE,
    },
    {
      title: `Or put ${machine} on ${workspace}’s network`,
      ...(its.local === undefined ? {} : { body: `${networkOf(its.local)}, where ${workspace} is at ${its.local}.` }),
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
        title: 'Check both are in the same tailnet',
        body: `Both are on Tailscale, but ${name} can’t reach ${workspace} at ${workspaceTailscale}: Tailscale’s admin console should list both, and its access rules let ${name} reach ${workspace}.`,
      }
    : reach.own.tailscale
      ? { title: `Run Tailscale on ${workspace} too`, body: `Signed in to the tailnet ${name} is on.` }
      : workspaceTailscale !== undefined
        ? {
            title: `Install Tailscale on ${name}`,
            body: `Signed in to the same tailnet as ${workspace}, which is on it already, at ${workspaceTailscale}.`,
            command: TAILSCALE,
          }
        : {
            title: 'Run Tailscale on both',
            body: `On ${workspace} and on ${name}, signed in to the same tailnet. On ${name}:`,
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
  if (reaches(reach)) return { title: `${name} reaches ${workspace}`, line: 'It connects in a moment.', tone: 'waiting', ways: [], tried }
  const title = never ? `${name} has never reached ${workspace}` : `${name} can’t reach ${workspace}`
  // The workspace as the worker was given it, and as it is now.
  const given = homeOf(reach.tried.map((one) => one.address))
  const now = addresses === undefined ? undefined : homeOf(addresses)
  const rejected = reach.tried.find((one) => one.result === 'rejected')
  if (rejected !== undefined)
    return {
      title,
      line: `${workspace} answered at ${hostOf(rejected.address)}, but didn’t take ${name}${rejected.detail === undefined ? '' : ` (${rejected.detail})`}.`,
      ways: [
        {
          title: `Remove ${name}, then add it again`,
          body: `${workspace} no longer takes the certificate it gave ${name}, as after it was removed: adding it again gives it a new one.`,
        },
      ],
      tried,
    }
  const elsewhere = reach.tried.find((one) => one.result === 'not-home')
  if (elsewhere !== undefined && !reach.tried.some((one) => one.result === 'refused'))
    return {
      title,
      line: `Something other than ${workspace} answers at ${hostOf(elsewhere.address)}: another computer at that address, on ${name}’s network.`,
      ways: [
        tailscaleWay(reach, words),
        {
          title: `Or put it on ${workspace}’s own network`,
          body: `${workspace}’s address there means another computer on ${name}’s.`,
        },
      ],
      tried,
    }
  if (reach.tried.some((one) => one.result === 'refused'))
    return {
      title,
      line: `${workspace} is there, but Althar there isn’t taking workers.`,
      ways: [
        { title: `Check Althar is running on ${workspace}`, body: 'A workspace takes workers while it runs, on the port it gave them.' },
      ],
      tried,
    }
  const ownLocal = reach.own.addresses.find((host) => local(host) && !onTailscale(host))
  const sameNetwork = ownLocal !== undefined && given.local !== undefined && networkOf(ownLocal) === networkOf(given.local)
  // Moved: the workspace isn't at the local address it gave the worker any more, as a laptop that changed networks isn't.
  const moved = given.local !== undefined && now?.local !== undefined && now.local !== given.local ? now.local : undefined
  const tailscale = tailscaleWay(reach, words)
  const where = ownLocal === undefined ? '' : networkOf(ownLocal)
  const onIt = reach.own.tailscale ? 'on Tailscale' : 'without Tailscale'
  if (moved !== undefined)
    return {
      title,
      line: `${workspace} isn’t at ${given.local ?? ''} any more: it’s at ${moved} now, on another network.`,
      ways: [
        tailscale,
        { title: `Or bring ${workspace} back to ${networkOf(given.local ?? moved)}`, body: `${name} connects again once it is.` },
      ],
      tried,
    }
  if (sameNetwork)
    return {
      title,
      line: `It’s on ${workspace}’s network, ${where}, but ${workspace} doesn’t answer it.`,
      ways: [
        {
          title: `Let Althar through ${workspace}’s firewall`,
          body: `Where ${workspace}’s firewall asks whether Althar may take incoming connections, allow it; or allow it in its firewall’s settings.`,
        },
        tailscale,
      ],
      tried,
    }
  return {
    title,
    line: where === '' ? `It’s ${onIt}, and on no local network.` : `It’s on another network, ${where}, ${onIt}.`,
    ways: [
      tailscale,
      {
        title: `Or put it on ${workspace}’s network`,
        ...(given.local === undefined ? {} : { body: `${networkOf(given.local)}, where ${workspace} is at ${given.local}.` }),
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
  const note = checkedAt === undefined ? {} : { note: `Checked at ${clock(checkedAt, now)}` }
  const asked = checking === true ? { checking: true } : {}
  // Turned away for its release: it reaches its workspace, which says why; only another workspace's having it since says more.
  if (behind !== undefined && found?.kind !== 'elsewhere') return { ...behindViewOf(words, behind), ...note, ...asked }
  if (found?.kind === 'reach') return { ...reachViewOf(found.reach, words, never), ...note, ...asked }
  const ways = waysBack(words.workspace, words.addresses ?? [], words.name)
  if (found?.kind === 'elsewhere')
    return {
      title: `${words.name} belongs to another workspace now`,
      line: `The computer at its SSH address was added to another workspace since, so it no longer connects to ${words.workspace}.`,
      ways: [{ title: `Remove ${words.name} here`, body: `${words.workspace} keeps it until you do.` }],
      ...note,
      ...asked,
    }
  if (found?.kind === 'off')
    return {
      title: `${words.name} doesn’t answer over SSH either`,
      line: 'It may be off, or on a network this computer can’t reach.',
      ways,
      ...note,
      ...asked,
    }
  const unknown = found?.kind === 'unknown' ? ' Its release can’t say what it tried: update it to find out.' : ''
  return never
    ? {
        title: `${words.name} hasn’t connected to ${words.workspace}`,
        line: `It may not reach ${words.workspace}.${unknown}`,
        tone: 'waiting',
        ways,
        ...asked,
      }
    : {
        title: since === undefined ? `${words.name} is offline` : `${words.name} has been offline since ${clock(since, now)}`,
        line: `It may be off, or unable to reach ${words.workspace}.${unknown}`,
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
const behindViewOf = ({ name, workspace }: ReachWords, behind: 'worker' | 'workspace'): WorkerReachView =>
  behind === 'worker'
    ? {
        title: `${name} needs updating`,
        line: `It runs an older Althar than ${workspace} can talk to.`,
        tone: 'failed',
        ways: [{ title: `Update ${name}`, body: 'It updates itself within the hour, or the way it was set up, and connects once it has.' }],
      }
    : {
        title: `Althar on ${workspace} needs updating`,
        line: `${name} runs a newer Althar than ${workspace} can talk to.`,
        tone: 'failed',
        ways: [{ title: `Update Althar on ${workspace}`, body: `${name} connects once it has.` }],
      }

/** The line under Never connected or Offline, on its row: why in a few words, or since when. */
export const awayLineOf = (workspace: string, { never, since, found, behind }: AwayFacts, now: Date = new Date()): string | undefined => {
  if (found?.kind === 'elsewhere') return 'Added to another workspace'
  if (behind !== undefined) {
    const update = behind === 'worker' ? 'Update it to connect' : `Update Althar on ${workspace} to connect`
    return since === undefined ? update : `Since ${clock(since, now)} · ${update}`
  }
  const cant = found?.kind === 'reach' && !reaches(found.reach)
  if (never) return cant ? `Can’t reach ${workspace}` : `Hasn’t connected to ${workspace}`
  if (since === undefined) return cant ? `Can’t reach ${workspace}` : undefined
  return cant ? `Since ${clock(since, now)} · Can’t reach ${workspace}` : `Since ${clock(since, now)}`
}

/** The code's way, once nothing has used it in a while: the ways a machine reaches its workspace, quiet, as nothing is known wrong. */
export const codeWaitedOf = (workspace: string, addresses: ReadonlyArray<string>): WorkerReachView => ({
  title: 'Nothing has used the code yet',
  line: `Where the line says it can’t reach ${workspace}:`,
  tone: 'waiting',
  ways: waysBack(workspace, addresses),
})

/**
 * One that reaches its workspace, its workspace taking its certificate, yet hasn't connected a while after: its service, most
 * likely, isn't running, or can't start. What it says there, and starting it again.
 */
export const unconnectedViewOf = ({ name, workspace }: ReachWords): WorkerReachView => ({
  title: `${name} reaches ${workspace}, but hasn’t connected`,
  line: `${workspace} takes it, so its own service isn’t connecting: it may not be running there.`,
  ways: [
    { title: 'See what its service says', body: `On ${name}:`, command: 'journalctl --user -u althar-worker.service -n 30 --no-pager' },
    { title: 'Start its service again', body: `On ${name}:`, command: 'systemctl --user restart althar-worker.service' },
  ],
})

/** A worker a code added that joined its workspace but hasn't connected: its worker port, not its enrollment's, is blocked. */
export const joinedViewOf = ({ name, workspace, addresses }: ReachWords): WorkerReachView => {
  const port = addresses?.[0] === undefined ? undefined : addresses[0].slice(addresses[0].lastIndexOf(':') + 1)
  return {
    title: `${name} joined ${workspace}, but hasn’t connected`,
    line: 'The line on the machine says what it tried.',
    ways: [
      {
        title: `Let Althar take connections on ${workspace}’s worker port`,
        body: `Where ${workspace}’s firewall asks whether Althar may take incoming connections, allow it${port === undefined ? '' : `: workers connect on port ${port}`}.`,
      },
      ...waysBack(workspace, addresses ?? [], name).slice(0, 1),
      {
        title: 'Then run the line above again on the machine',
        body: `It joins as the same worker, given ${workspace}’s addresses as they are now, and tries again.`,
      },
    ],
  }
}
