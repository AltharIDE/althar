import { useCallback, useEffect, useRef, useState } from 'react'

import type { WorkspaceWorkers } from '@althar/contracts'
import type { WorkerCodeView, WorkerSetupView } from '@althar/ui/setup'

import type { SshWorkspaceTarget } from '../../../../workspaces/workspaces'
import { WORKER_STEPS, type WorkerCheck, type WorkerReleaseState, type WorkerSetup } from '../../../../workspaces/workers'
import { useServices } from '../../../data/Services'
import {
  awayViewOf,
  codeWaitedOf,
  hostOf,
  joinedViewOf,
  reaches,
  reachViewOf,
  type ReachWords,
  unconnectedViewOf,
} from '../../../shared/computers/workerReach'

/*
 * Add a worker, from Settings › Computers (ADR-103): an SSH address, and main installs the worker there
 * (`main/workspaces/workerSetup.ts`); once the worker has made its key, this window has its own workspace sign it (`AddWorker`)
 * and hands what the workspace gave back to main, which starts the worker as a service. Or a one-time code, and the line
 * that takes it on a machine without SSH. Once the worker it added connects, the dialog closes onto its sheet, where
 * its projects are picked and its agents signed in. Its last step is that connection: where it hasn't come a while after
 * the worker started (`CONNECT_GRACE`), main asks the worker over SSH whether it reaches its workspace, and the step fails
 * there with what it found and what to do, rather than the dialog waiting for ever. With a code, a worker that
 * connects opens its sheet the same way; where nothing has used the code in a while (`CODE_GRACE`), it says the ways a
 * machine reaches its workspace.
 *
 * Pressing Add shows its first step at once; the steps follow as main says them.
 */

/** How long after its check a worker has to connect before it is asked why not: its first round of addresses, and some. */
export const CONNECT_GRACE = 10_000
/** Asked and reaching its workspace, how long before it is asked again, where it still hasn't connected. */
export const REACH_AGAIN = 20_000
/**
 * Found reaching its workspace, how long it has to connect before the step fails saying it hasn't: its workspace takes its
 * certificate there, so only its own service keeps it from connecting.
 */
export const CONNECT_DEADLINE = 60_000
/** How long a code waits unused before the dialog says the ways a machine reaches its workspace. */
export const CODE_GRACE = 60_000

/** Where the code's line fetches the bootstrap from, where it's said: beside the newest host release that has it. */
export const workerScript = (base: string) => `${base}/althar-worker.sh`

const text = {
  emptyAddress: 'Give its SSH address, as you would after ssh.',
  badAddress: 'That isn’t an SSH address. Use a name from your SSH config, or user@host.',
  codeFailed: 'The workspace couldn’t make a code.',
  noRelease: 'There’s no Althar release with workers yet.',
  newest: (newest: string | null) =>
    newest === null
      ? 'No host release is published. Check again once one is out.'
      : `The newest host release, ${newest}, came before workers. Check again once a newer one is out.`,
  releaseUnknown: 'Couldn’t find out which release to install from. Check your connection, then check again.',
}

/** Where no release can add a worker, in words: for both ways, before anything is pressed. */
export const unavailableOf = (release: WorkerReleaseState | null) =>
  release?.kind === 'none' ? { title: text.noRelease, body: text.newest(release.newest) } : null

/** An address as the person types it: `user@host`, `host`, or with `:port`. */
export const sshTargetOf = (address: string): SshWorkspaceTarget | null => {
  const value = address.trim().replace(/^ssh\s+/u, '')
  const match = /^((?:[a-zA-Z0-9_][a-zA-Z0-9_.-]*@)?(?:[a-zA-Z0-9_][a-zA-Z0-9_.-]*|\[[a-fA-F0-9:]+\]))(?::(\d{1,5}))?$/u.exec(value)
  if (match === null) return null
  const port = match[2] === undefined ? undefined : Number(match[2])
  if (port !== undefined && (port < 1 || port > 65_535)) return null
  return { target: match[1]!, ...(port === undefined ? {} : { port }) }
}
const addressOf = (target: SshWorkspaceTarget) => (target.port === undefined ? target.target : `${target.target}:${target.port}`)

/** Where it stopped, in words: what happened, what to do, and whether trying again can help. */
export const problemOf = (
  code: string,
  setup: Pick<WorkerSetup, 'name' | 'target'> & { readonly version?: string | undefined },
  said?: string,
): NonNullable<WorkerSetupView['problem']> => {
  const name = setup.name
  switch (code) {
    case 'AuthFailed':
      return {
        title: `Couldn’t sign in to ${name} over SSH.`,
        body: 'Check that this works from here with your SSH key:',
        command: `ssh ${setup.target.target}`,
        retry: true,
      }
    case 'Unreachable':
      return { title: `${name} couldn’t be reached.`, body: 'Check its address, and that it’s on and reachable from here.', retry: true }
    case 'HostKeyChanged':
      return {
        title: `${name}’s SSH key isn’t the one you trusted before.`,
        body: 'Where you expect that, as for a machine set up again, forget its old key, then try again:',
        command: `ssh-keygen -R ${name}`,
        retry: true,
      }
    case 'UnsupportedOS':
    case 'UnsupportedArchitecture':
      return { title: 'A worker needs 64-bit Linux, on x64 or arm64.', retry: false }
    case 'NoSystemd':
    case 'NoUserManager':
      return { title: 'A worker needs systemd, with a service manager for its user.', retry: false }
    case 'NotEnoughDisk':
      return { title: `${name} hasn’t the room for the worker.`, body: 'Free a gigabyte or so, then try again.', retry: true }
    // Found out as it starts, with the newest release's version; or the release it was given has no worker in it.
    case 'NoWorkerRelease':
      return { title: text.noRelease, body: text.newest(said ?? null), retry: true }
    case 'NoWorker':
      return {
        title: text.noRelease,
        ...(setup.version === undefined ? {} : { body: text.newest(setup.version) }),
        retry: true,
      }
    case 'NoRelease':
      return {
        title: 'There’s no Althar release to install yet.',
        body: 'Set the worker up by hand for now, from the host’s README.',
        retry: false,
      }
    case 'ReleaseRejected':
      return { title: 'The release didn’t pass its signature check.', body: 'Nothing was installed.', retry: true }
    case 'CannotDownload':
    case 'UploadFailed':
      return { title: `The release couldn’t get to ${name}.`, retry: true }
    case 'AccountConflict':
      return {
        title: `${name} has a user named althar that Althar didn’t make.`,
        body: 'Reach it as a user of your own instead.',
        retry: false,
      }
    case 'LingerOff':
      return {
        title: `${name} would stop the worker whenever you log out.`,
        body: 'Its login can’t keep services running on its own. Have its administrator run this, then try again:',
        ...(said === undefined ? {} : { command: said }),
        retry: true,
      }
    case 'NoPublicKey':
      return {
        title: 'Althar couldn’t tell which of your SSH keys logged in, to make the worker’s user with it.',
        body: 'Reach it as a user of your own rather than root, or load your key into ssh-agent.',
        retry: true,
      }
    case 'WorkerNotAdded':
      return { title: said ?? 'The workspace couldn’t sign the worker’s key.', retry: true }
    case 'Stopped':
      return { title: 'Stopped.', retry: true }
    default:
      // What it said goes to Althar's log (main.log), not here: a short line only.
      return { title: 'Adding the worker stopped.', retry: true }
  }
}

/** An agent's name list in words: Claude Code, or Claude Code and Codex. */
const andList = (names: ReadonlyArray<string>) =>
  names.length <= 1 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`

/** What a worker's check found, in a line, where nothing stops a task there. */
export const checkedLine = (check: WorkerCheck) => {
  const started = check.agents.filter((agent) => agent.started === true).map((agent) => agent.name)
  return started.length === 0
    ? 'Its sandbox starts. Sign its agents in on its sheet.'
    : `Its sandbox starts, and ${andList(started)} started.`
}

/**
 * What a worker's check found that stops a task there, in words: its sandbox, which a task's agent can't run without, and
 * what lets it; or an agent that couldn't start, with its words. Undefined where nothing does.
 */
export const checkProblem = (check: WorkerCheck, name: string): NonNullable<WorkerSetupView['problem']> | undefined => {
  if (!check.sandbox.starts) {
    const fix = check.sandbox.fix
    switch (check.sandbox.problem) {
      case 'NoUserNamespaces':
        return {
          title: `Its agents’ sandbox can’t start on ${name}.`,
          body:
            check.allowed === 'NeedsAdministrator'
              ? 'Its login can’t use sudo without a password. Have its administrator run this once, then check again:'
              : check.allowed === 'SandboxStillFails'
                ? 'It still can’t after that. Have its administrator look at this, then check again:'
                : fix === undefined
                  ? 'This Linux keeps user namespaces off, which the sandbox needs. Have its administrator turn them on.'
                  : 'This Linux lets only programs it names make the namespaces the sandbox needs. Allow the worker’s once, as an administrator:',
          ...(fix === undefined ? {} : { command: fix }),
          retry: true,
        }
      case 'NoBubblewrap':
      case 'NoSocat':
        return {
          title: `The worker on ${name} is missing what its sandbox needs.`,
          body: 'Try again to install it afresh.',
          retry: true,
        }
      default:
        return { title: `Its agents’ sandbox can’t start on ${name}.`, body: 'Althar’s log says what it found.', retry: true }
    }
  }
  const failed = check.agents.find((agent) => agent.started === false)
  if (failed !== undefined)
    return {
      title: `${failed.name} couldn’t start on ${name}.`,
      ...(failed.message === undefined ? {} : { body: failed.message }),
      retry: true,
    }
  return undefined
}

/** Whether the worker a setup added passed its check, or comes from a release that doesn't check itself. */
export const checkPassed = (setup: Pick<WorkerSetup, 'phase' | 'at'>) => setup.phase === 'done' && setup.at >= WORKER_STEPS.length

/**
 * Its last step, once checked: waiting for it to connect, finding out why not, or what it found. One that can't reach
 * its workspace fails the step; one that reaches it, connects in a moment.
 */
export const connectOf = (setup: WorkerSetup, words: Omit<ReachWords, 'name'>, overdue = false): WorkerSetupView['connect'] => {
  if (!checkPassed(setup)) return undefined
  const reaching = setup.reaching === true
  const found = setup.reach
  const named = { ...words, name: setup.name }
  if (found === undefined) return { reaching }
  if (found.kind === 'reach')
    return reaches(found.reach)
      ? overdue
        ? { reaching, reach: unconnectedViewOf(named), failed: `It reaches ${words.workspace}, but hasn’t connected.` }
        : { reaching, reach: reachViewOf(found.reach, named) }
      : { reaching, reach: reachViewOf(found.reach, named), failed: `It can’t reach ${words.workspace}.` }
  return {
    reaching,
    reach: awayViewOf(named, { never: true, found }),
    failed:
      found.kind === 'off'
        ? 'It doesn’t answer over SSH any more.'
        : found.kind === 'elsewhere'
          ? 'Its computer belongs to another workspace now.'
          : `It hasn’t connected to ${words.workspace}.`,
  }
}

/** A setup as the kit's dialog draws it; `words`, the workspace it joins, for its last step's. */
export const setupView = (
  setup: WorkerSetup,
  words: Omit<ReachWords, 'name'> = { workspace: 'its workspace' },
  /** Found reaching its workspace, it hasn't connected by its deadline (`CONNECT_DEADLINE`). */
  overdue = false,
): WorkerSetupView => ({
  name: setup.name,
  phase: setup.phase,
  at: setup.at,
  facts: setup.facts,
  progress:
    setup.progress === undefined
      ? undefined
      : {
          fraction: setup.progress.total === 0 ? 0 : setup.progress.bytes / setup.progress.total,
          megabytes: Math.round(setup.progress.total / 1_048_576),
          sending: setup.sending === true,
        },
  version: setup.version,
  hostKey: setup.hostKey === undefined ? undefined : { fingerprint: setup.hostKey.fingerprint, type: setup.hostKey.type },
  problem:
    setup.phase === 'done' && setup.check !== undefined
      ? checkProblem(setup.check, setup.name)
      : setup.problem === undefined
        ? undefined
        : problemOf(setup.problem.code, setup, setup.problem.said),
  checked: setup.check === undefined ? undefined : checkPassed(setup) ? checkedLine(setup.check) : undefined,
  checking: setup.checking === true,
  // One press over SSH: sudo, where the login may; once it couldn't, the command stays to copy.
  canAllow:
    setup.check !== undefined && !setup.check.sandbox.starts && setup.check.sandbox.fix !== undefined && setup.check.allowed === undefined,
  connect: connectOf(setup, words, overdue),
})

/** The code's way as the dialog draws it: its line, being made, or why the workspace made none. */
export const codeView = (
  code: { readonly code: string; readonly expiresAt: number } | null,
  failed: string | null,
  now: number,
  /** Where the release's files are: the line takes the script and the release from there. Null while it's found out. */
  base: string | null,
): WorkerCodeView =>
  failed !== null
    ? { command: null, failed }
    : code === null || code.expiresAt <= now || base === null
      ? { command: null }
      : { command: `curl -fsSL ${workerScript(base)} | ALTHAR_RELEASE_BASE=${base} sh -s -- join '${code.code}'` }

/** The code's line, and once nothing has used it a while, the ways a machine reaches its workspace. */
const withWaited = (view: WorkerCodeView, waited: WorkerCodeView['waited']): WorkerCodeView =>
  view.command === null || waited === undefined ? view : { ...view, waited }

export interface AddWorkerModel {
  readonly way: 'ssh' | 'code'
  readonly setWay: (way: 'ssh' | 'code') => void
  readonly address: string
  readonly setAddress: (value: string) => void
  readonly addressError: string | null
  readonly add: () => void
  readonly setup: WorkerSetupView | null
  readonly trust: () => void
  readonly again: () => void
  readonly stop: () => void
  /** Its check again, once added; and allowing its sandbox with sudo over SSH. */
  readonly checkWorker: () => void
  readonly allow: () => void
  /** Asks the worker again whether it reaches its workspace, where it hasn't connected. */
  readonly reach: () => void
  readonly code: WorkerCodeView | null
  /** Where no release can add a worker: said in place of both ways. */
  readonly unavailable: { readonly title: string; readonly body: string } | null
  /** Check again is pressed and not yet answered. */
  readonly checking: boolean
  /** Asks afresh whether a release can, and the workspace for a code where it made none. */
  readonly check: () => void
  /** Closes it; a setup that went on stays as it is, and one that ended is put away. */
  readonly close: () => void
  /** This build can add one over SSH. */
  readonly ssh: boolean
}

/**
 * Adding a worker while the dialog is `open`. `here`: the window's workspace is this computer, so the address SSH came from
 * reaches it. `workers`: the workspace's, as read; `added` once the worker it added has connected.
 */
export const useAddWorker = ({
  open,
  here,
  workspace = 'its workspace',
  workers,
  onClose,
  added,
}: {
  open: boolean
  here: boolean
  /** The workspace it joins, as the window names it: This Mac, or the workspace's own name. */
  workspace?: string
  workers: WorkspaceWorkers | null
  onClose: () => void
  added: (workerId: string) => void
}): AddWorkerModel => {
  const { client, host } = useServices()
  const bridge = host.workers
  const [way, setWay] = useState<'ssh' | 'code'>(bridge === undefined ? 'code' : 'ssh')
  const [address, setAddress] = useState('')
  const [addressError, setAddressError] = useState<string | null>(null)
  const [setup, setSetup] = useState<WorkerSetup | null>(null)
  const [code, setCode] = useState<{ code: string; expiresAt: number } | null>(null)
  const [codeFailed, setCodeFailed] = useState<string | null>(null)
  const [now, setNow] = useState(() => Date.now())
  const [release, setRelease] = useState<WorkerReleaseState | null>(null)
  const [releaseFailed, setReleaseFailed] = useState(false)
  const [checks, setChecks] = useState(0)
  // Check again pressed and not yet answered: what it said before stays meanwhile, its button saying it's checking.
  const [checking, setChecking] = useState(false)
  // A code asked again by Check again, where the workspace made none: its error stays shown until this one is answered.
  const [codeAsking, setCodeAsking] = useState(false)
  const codeAsked = useRef(0)
  const enrolled = useRef<string | null>(null)
  // The codes this dialog made, by their ids: the worker that joins with one of them is the one it added.
  const [codeIds, setCodeIds] = useState<ReadonlySet<string>>(new Set())
  const [codeMadeAt, setCodeMadeAt] = useState<number | null>(null)
  // The workspace's hosts as the code was made: a code made before they changed sends a worker to where it isn't.
  const [codeHosts, setCodeHosts] = useState<string | null>(null)
  // Found reaching its workspace, and past its deadline to connect.
  const [overdue, setOverdue] = useState(false)

  useEffect(() => {
    if (bridge === undefined) return
    let live = true
    void bridge.setup().then((kept) => live && setSetup(kept))
    const stop = bridge.onSetup(setSetup)
    return () => {
      live = false
      stop()
    }
  }, [bridge])

  // Its key made: this window's own workspace signs it, and main hands that to the worker. Once a key.
  useEffect(() => {
    if (bridge === undefined || setup?.phase !== 'enroll' || setup.publicKey === undefined || enrolled.current === setup.publicKey) return
    enrolled.current = setup.publicKey
    client.addWorker({ publicKey: setup.publicKey, name: setup.name, ssh: addressOf(setup.target) }).then(
      (grant) => void bridge.act({ kind: 'enroll', grant }),
      (error: unknown) => {
        enrolled.current = null
        setSetup((was) =>
          was === null
            ? was
            : { ...was, phase: 'failed', problem: { code: 'WorkerNotAdded', said: error instanceof Error ? error.message : undefined } },
        )
        // Main keeps it in the log and tells every window.
        void bridge.act({ kind: 'unsigned', said: error instanceof Error ? error.message : String(error) })
      },
    )
  }, [bridge, client, setup])

  // Whether a release can add a worker, asked as the dialog opens: no press waits on it, and main asks again as setup starts.
  useEffect(() => {
    if (!open || bridge === undefined) return
    let live = true
    bridge.release(checks > 0).then(
      (found) => {
        if (!live) return
        setRelease(found)
        setReleaseFailed(false)
        setChecking(false)
      },
      () => {
        if (!live) return
        setRelease(null)
        setReleaseFailed(true)
        setChecking(false)
      },
    )
    return () => {
      live = false
    }
  }, [bridge, checks, open])

  // Started, checked and connected: the dialog gives way to its sheet. One its check stopped stays, with what to do.
  const workerId = setup !== null && checkPassed(setup) ? setup.workerId : undefined
  const connected = workerId !== undefined && workers?.workers.some((one) => one.workerId === workerId && one.connected) === true
  const shown = useRef<string | null>(null)
  useEffect(() => {
    if (!connected || workerId === undefined || bridge === undefined || shown.current === workerId) return
    shown.current = workerId
    // Main says it is put away; the dialog is closed meanwhile.
    void bridge.act({ kind: 'dismiss' })
    added(workerId)
  }, [added, bridge, connected, workerId])

  // Checked and not connected a while after: the worker is asked why, over SSH. Asked and reaching its workspace, it is asked
  // again a while later where it still hasn't; one found unable waits for Check again, or connects by itself.
  const reachFound = setup?.reach
  const reachingNow = setup?.reaching === true
  const unconnected = workerId !== undefined && !connected && setup?.phase === 'done'
  const homeAddresses = workers?.addresses
  const reachesNow = reachFound?.kind === 'reach' && reaches(reachFound.reach)
  useEffect(() => {
    if (!unconnected || bridge === undefined || reachingNow || overdue) return
    if (reachFound !== undefined && !reachesNow) return
    // oxlint-disable-next-line althar/one-clock -- the window's own wait for a worker it added, not the runtime's.
    const timer = setTimeout(
      () => {
        setSetup((was) => (was === null ? was : { ...was, reaching: true }))
        void bridge.act({ kind: 'reach', ...(homeAddresses === undefined ? {} : { addresses: homeAddresses }) })
      },
      reachFound === undefined ? CONNECT_GRACE : REACH_AGAIN,
    )
    return () => clearTimeout(timer)
  }, [bridge, homeAddresses, overdue, reachFound, reachesNow, reachingNow, unconnected])
  // Its workspace takes it, yet it hasn't connected by its deadline: the step fails saying so, rather than waiting for ever.
  useEffect(() => {
    if (!unconnected || !reachesNow || overdue) return
    // oxlint-disable-next-line althar/one-clock -- the window's own wait for a worker it added, not the runtime's.
    const timer = setTimeout(() => setOverdue(true), CONNECT_DEADLINE)
    return () => clearTimeout(timer)
  }, [overdue, reachesNow, unconnected])

  // The worker that joined with a code this dialog made, by the code's id as its workspace says it: never another worker added
  // meanwhile from elsewhere. Once it connects, the dialog gives way to its sheet, as one added over SSH does.
  const joiner = way === 'code' ? workers?.workers.find((one) => one.joinedWith?.some((id) => codeIds.has(id)) === true) : undefined
  const joinerConnected = joiner?.connected === true ? joiner.workerId : undefined
  useEffect(() => {
    if (!open || joinerConnected === undefined || shown.current === joinerConnected) return
    shown.current = joinerConnected
    // Its code is used: the next dialog makes a new one.
    setCode(null)
    setCodeMadeAt(null)
    setCodeIds(new Set())
    added(joinerConnected)
  }, [added, joinerConnected, open])
  // The workspace's addresses changed since the code was made (another network, Tailscale): a new code, which gives the new ones.
  const hostsNow = homeAddresses === undefined ? null : homeAddresses.map(hostOf).join(' ')
  // Joined and not connected too: run again on the machine, the new code joins it as the same worker, with the new ones.
  const staleCode = code !== null && codeHosts !== null && hostsNow !== null && hostsNow !== codeHosts && joiner?.connected !== true

  // A code, once that way is chosen, and a new one once it has expired.
  // A code made before the workspace's addresses changed is over too: a new one gives the new ones.
  const expired = code !== null && (code.expiresAt <= now || staleCode)
  useEffect(() => {
    if (!open || way !== 'code' || (code !== null && !expired) || codeFailed !== null) return
    let live = true
    client.createWorkerCode({ name: 'Worker' }).then(
      (made) => {
        if (!live) return
        setCode(made)
        const { id } = made
        if (id !== undefined) setCodeIds((ids) => new Set(ids).add(id))
        setCodeHosts(hostsNow)
        // A code made again as one expires keeps the wait the first one started.
        // oxlint-disable-next-line althar/one-clock -- the window's own wait for a code to be used, not the runtime's.
        setCodeMadeAt((at) => at ?? Date.now())
      },
      (error: unknown) => live && setCodeFailed(error instanceof Error ? error.message : text.codeFailed),
    )
    return () => {
      live = false
    }
  }, [client, code, codeFailed, expired, hostsNow, open, way])
  useEffect(() => {
    if (!open || way !== 'code') return
    // How long it still works, as the person reads it: a quarter-minute is close enough.
    // oxlint-disable-next-line althar/one-clock -- the window's countdown, not the runtime's.
    const timer = setInterval(() => setNow(Date.now()), 15_000)
    return () => clearInterval(timer)
  }, [open, way])

  const add = useCallback(() => {
    if (bridge === undefined) return
    if (address.trim() === '') return setAddressError(text.emptyAddress)
    const target = sshTargetOf(address)
    if (target === null) return setAddressError(text.badAddress)
    setAddressError(null)
    enrolled.current = null
    setOverdue(false)
    // Its first step shows in this frame; main's word follows.
    const name = target.target.split('@').at(-1) ?? target.target
    setSetup({ target, name, phase: 'running', at: 0, log: [] })
    bridge.setUp(target, here).catch((error: unknown) => {
      setSetup(null)
      setAddressError(error instanceof Error ? error.message : text.badAddress)
    })
  }, [address, bridge, here])

  const close = useCallback(() => {
    if (setup !== null && (setup.phase === 'failed' || setup.phase === 'done')) {
      void bridge?.act({ kind: 'dismiss' })
      setSetup(null)
    }
    setCode(null)
    setCodeFailed(null)
    setCodeMadeAt(null)
    setCodeIds(new Set())
    setCodeHosts(null)
    // A code asked again and not yet answered is dropped with the dialog.
    codeAsked.current++
    setCodeAsking(false)
    onClose()
  }, [bridge, onClose, setup])

  return {
    way,
    setWay: (chosen) => {
      setWay(chosen)
      setCodeFailed(null)
      // A code asked again and not yet answered is dropped: back on the code's way, the one asked then is the only one shown.
      codeAsked.current++
      setCodeAsking(false)
    },
    address,
    setAddress: (value) => {
      setAddress(value)
      setAddressError(null)
    },
    addressError,
    add,
    setup: setup === null ? null : setupView(setup, { workspace, addresses: workers?.addresses }, overdue),
    trust: () => {
      setSetup((was) => (was === null ? was : { ...was, phase: 'running' }))
      void bridge?.act({ kind: 'trust' })
    },
    again: () => {
      enrolled.current = null
      setSetup((was) => (was === null ? was : { ...was, phase: 'running', at: 0 }))
      void bridge?.act({ kind: 'again' })
    },
    stop: () => {
      void bridge?.act({ kind: 'stop' })
    },
    // Each shows it checking at once; main's word follows.
    checkWorker: () => {
      setSetup((was) => (was === null ? was : { ...was, checking: true }))
      void bridge?.act({ kind: 'check' })
    },
    allow: () => {
      setSetup((was) => (was === null ? was : { ...was, checking: true }))
      void bridge?.act({ kind: 'sandbox' })
    },
    reach: () => {
      setSetup((was) => (was === null ? was : { ...was, reaching: true }))
      void bridge?.act({ kind: 'reach', ...(homeAddresses === undefined ? {} : { addresses: homeAddresses }) })
    },
    code:
      way === 'code'
        ? withWaited(
            codeView(
              staleCode ? null : code,
              codeFailed ?? (releaseFailed && release === null ? text.releaseUnknown : null),
              now,
              // Outside Althar's own window, no release is asked: the line can't be given.
              release?.kind === 'ready' ? release.base : null,
            ),
            // Joined and not connected: its worker port is what's blocked. Else, a while unused: the ways back.
            joiner !== undefined && !joiner.connected
              ? joinedViewOf({ name: joiner.name ?? 'The machine', workspace, addresses: workers?.addresses })
              : codeMadeAt !== null && now - codeMadeAt >= CODE_GRACE
                ? codeWaitedOf(workspace, workers?.addresses ?? [])
                : undefined,
          )
        : null,
    unavailable: unavailableOf(release),
    checking: checking || codeAsking,
    check: () => {
      setChecking(true)
      setChecks((count) => count + 1)
      if (codeFailed === null) return
      // The workspace's code is asked again too, where it couldn't make one: its error and Checking… stay until it answers.
      const asked = ++codeAsked.current
      setCodeAsking(true)
      client.createWorkerCode({ name: 'Worker' }).then(
        (made) => {
          if (codeAsked.current !== asked) return
          setCode(made)
          setCodeFailed(null)
          setCodeAsking(false)
        },
        (error: unknown) => {
          if (codeAsked.current !== asked) return
          setCodeFailed(error instanceof Error ? error.message : text.codeFailed)
          setCodeAsking(false)
        },
      )
    },
    close,
    ssh: bridge !== undefined,
  }
}
