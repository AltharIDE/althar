import { useEffect, useRef, useState, type ReactNode } from 'react'
import { WORKSPACES_DOCS } from '../../shared/window/links'
import { device } from '../../shared/words/device'
import { inOrder } from '@althar/ui/lib'
import { Icon } from '@althar/ui/foundations'
import { AskCard, Caret, Code, CopyButton, Disclosure, DisclosureTrigger, Fold, Spinner } from '@althar/ui/primitives'
import { SetupFailed, SetupHostKey, type SetupStepState, SetupSteps } from '@althar/ui/setup'
import { Snippet } from '@althar/ui/thread'
import { words } from '@althar/words'

import {
  SETUP_STEPS,
  isWslTarget,
  targetName,
  type SetupAction,
  type SetupTarget,
  type WorkspaceSetup,
  type WorkspacesHost,
  type WslWorkspaceTarget,
} from '../../../workspaces/workspaces'
import { optionsOf, targetOf } from './ConnectWorkspace'
import type { Flow } from './useFlow'
import { workspaceProblem, hostOf, useWorkspaceSetup } from './useWorkspaces'
import { wslText } from './useWsl'
import workspaces from './Workspaces.module.css'
import s from './SetUp.module.css'

/*
 * Setting a workspace up, as main runs it (main/workspaces/setup.ts): a run of steps on a server over SSH, or in a distro in
 * WSL on this PC, each said as it goes, with what it ran kept to show. It goes on with the dialog closed, on the window's
 * workspaces chip, and picks up again after Althar quits. Here: what each step did, where it stopped and what to do, and
 * the buttons for where it stands.
 */

/** Setting a workspace up on a server by hand, in the workspaces docs. */
export const BY_HAND = `${WORKSPACES_DOCS}#setting-up`

export interface Trouble {
  /** What happened, in a line. */
  readonly title: string
  /** What to do about it. */
  readonly body: ReactNode
  /** A command to copy, for the server or a terminal here. */
  readonly command?: string
  /** Try again can help; where it can't (a server that can't run a workspace), there's none. */
  readonly retry: boolean
  /**
   * A way round it, beside Try again: send althar-host from here; turn systemd on in a distro and restart it (or only
   * restart it, where it's on already); or choose another distro.
   */
  readonly other?: 'upload' | 'systemd' | 'restart' | 'pick'
}

const text = words.app.connections.setUp
const JOURNAL = 'journalctl --user -u althar-host.service -n 60'
const SSH_CONFIG = '~/.ssh/config'
const PRINT_HOST_KEY = 'ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub'

/** What stopped a setup, in words: what happened, what to do, and the command that does it. */
export const troubleOf = (code: string, setup: WorkspaceSetup): Trouble => {
  if (isWslTarget(setup.target)) return wslTroubleOf(code, setup.target, setup.at)
  const target = setup.target.target
  const host = hostOf(target)
  const port = setup.target.port === undefined ? '' : ` -p ${setup.target.port}`
  const { troubles } = text
  switch (code) {
    case 'AuthFailed':
      return {
        title: troubles.authFailed.title(device.this),
        body: inOrder(troubles.authFailed.body<ReactNode>(<Code key="config">{SSH_CONFIG}</Code>)),
        command: `ssh-copy-id${port} ${target}`,
        retry: true,
      }
    case 'Unreachable':
    case 'Dropped': {
      const said = code === 'Dropped' ? troubles.dropped : troubles.unreachable
      return {
        title: said.title(host),
        body: said.body,
        command: `ssh${port} ${target}`,
        retry: true,
      }
    }
    case 'HostKeyChanged':
      return {
        title: troubles.keyChanged.title(host, device.this),
        body: troubles.keyChanged.body,
        command: `ssh-keygen -R ${host}`,
        retry: true,
      }
    case 'KeyScanFailed':
      return {
        title: troubles.keyScan.title(host),
        body: troubles.keyScan.body,
        command: `ssh${port} ${target}`,
        retry: true,
      }
    case 'UnsupportedOS':
    case 'UnsupportedArchitecture':
      return {
        title: troubles.unsupported.title(host),
        body: troubles.unsupported.body,
        retry: false,
      }
    case 'NoSystemd':
      return {
        title: troubles.noSystemd.title,
        body: troubles.noSystemd.body,
        retry: false,
      }
    case 'NoUserManager':
      return {
        title: troubles.noUserManager.title,
        body: troubles.noUserManager.body,
        retry: true,
      }
    case 'NotEnoughDisk':
    case 'DiskUnavailable':
      return {
        title: troubles.disk.title(host),
        body: troubles.disk.body,
        command: 'df -h ~',
        retry: true,
      }
    case 'NoRelease':
      return {
        title: troubles.noRelease.title,
        body: (
          <>
            {inOrder(
              troubles.noRelease.body<ReactNode>(
                <a key="byHand" className={s.link} href={BY_HAND} target="_blank" rel="noreferrer">
                  {troubles.noRelease.byHand}
                </a>,
              ),
            )}
          </>
        ),
        retry: false,
      }
    case 'CannotDownload':
      return {
        title: troubles.cannotDownload.title(host),
        body: troubles.cannotDownload.body(device.this),
        retry: true,
        other: 'upload',
      }
    case 'UploadFailed':
      return {
        title: troubles.uploadFailed.title(device.this),
        body: troubles.uploadFailed.body(device.this),
        retry: true,
      }
    case 'SignatureMismatch':
    case 'ReleaseExtractionFailed':
    case 'ReleaseRejected':
      return {
        title: troubles.badRelease.title,
        body: troubles.badRelease.body,
        retry: true,
      }
    case 'NeedsNewerApp':
      return { title: troubles.needsNewerApp.title, body: troubles.needsNewerApp.body, retry: false }
    case 'KnownHostsUnwritable':
      return {
        title: troubles.knownHosts.title(host),
        body: troubles.knownHosts.body,
        command: `ssh${port} ${target}`,
        retry: true,
      }
    case 'IdentityMismatch':
      return {
        title: troubles.identity.title(host),
        body: troubles.identity.body,
        command: JOURNAL,
        retry: true,
      }
    case 'LockHeld':
      return {
        title: troubles.lockHeld.title(host),
        body: troubles.lockHeld.body,
        retry: true,
      }
    case 'AccountConflict':
      return {
        title: troubles.accountConflict.title(host),
        body: troubles.accountConflict.body,
        retry: false,
      }
    case 'DedicatedUserRequired':
    case 'AccountCreationFailed':
    case 'AccountKeyFailed':
    case 'AccountLingerFailed':
    case 'InvalidPublicKey':
    case 'NoPublicKey':
      return {
        title: troubles.account.title(host),
        body: code === 'NoPublicKey' || code === 'InvalidPublicKey' ? troubles.account.noKey : troubles.account.body,
        retry: true,
      }
    default:
      return {
        title: troubles.other.title(host, setup.at),
        body: troubles.other.body,
        command: JOURNAL,
        retry: true,
      }
  }
}

/** A command run in the distro from a Windows terminal, as the user the workspace runs as there. */
const inDistro = (target: WslWorkspaceTarget, command: string) =>
  `wsl --distribution ${target.distro}${target.user === undefined ? '' : ` --user ${target.user}`} -- ${command}`
const SHUTDOWN = 'wsl --shutdown'

/** What stopped a setup in a distro, in words: WSL's own troubles, and a server's said of the distro, each command for a Windows terminal. */
export const wslTroubleOf = (code: string, target: WslWorkspaceTarget, at: number): Trouble => {
  const distro = target.distro
  const { troubles } = wslText.setUp
  switch (code) {
    case 'WslDistroMissing':
      return { title: troubles.missing.title(distro), body: troubles.missing.body, retry: false, other: 'pick' }
    case 'WslNotInstalled':
      return {
        title: troubles.notInstalled.title(device.this),
        body: troubles.notInstalled.body(device.this),
        command: 'wsl --install',
        retry: true,
      }
    case 'WslWontStart':
      return { title: troubles.wontStart.title(distro), body: troubles.wontStart.body, command: SHUTDOWN, retry: true }
    case 'Unreachable':
    case 'Dropped':
      return { title: troubles.dropped.title(distro), body: troubles.dropped.body, command: inDistro(target, 'true'), retry: true }
    case 'NoSystemd':
      return { title: troubles.noSystemd.title(distro), body: troubles.noSystemd.body(distro), retry: false, other: 'systemd' }
    case 'SystemdPending':
      return {
        title: troubles.systemdPending.title(distro),
        body: troubles.systemdPending.body(distro),
        command: `wsl --terminate ${distro}`,
        retry: false,
        other: 'restart',
      }
    case 'NoUserManager':
      return {
        title: troubles.noUserManager.title(distro),
        body: troubles.noUserManager.body(distro),
        command: `wsl --terminate ${distro}`,
        retry: true,
      }
    case 'UnsupportedOS':
    case 'UnsupportedArchitecture':
      return { title: troubles.unsupported.title(distro), body: troubles.unsupported.body, retry: false, other: 'pick' }
    case 'AccountConflict':
      return { title: troubles.accountConflict.title(distro), body: troubles.accountConflict.body(distro), retry: false, other: 'pick' }
    case 'DedicatedUserRequired':
    case 'AccountCreationFailed':
    case 'AccountLingerFailed':
      return { title: troubles.account.title(distro), body: troubles.account.body(distro), retry: true }
    case 'UploadFailed':
    case 'CannotDownload':
      return {
        title: troubles.uploadFailed.title(device.this, distro),
        body: troubles.uploadFailed.body,
        command: SHUTDOWN,
        retry: true,
      }
    case 'NotEnoughDisk':
    case 'DiskUnavailable':
      return { title: text.troubles.disk.title(distro), body: text.troubles.disk.body, command: inDistro(target, 'df -h ~'), retry: true }
    case 'NoRelease':
      return {
        title: text.troubles.noRelease.title,
        body: (
          <>
            {inOrder(
              text.troubles.noRelease.body<ReactNode>(
                <a key="byHand" className={s.link} href={BY_HAND} target="_blank" rel="noreferrer">
                  {text.troubles.noRelease.byHand}
                </a>,
              ),
            )}
          </>
        ),
        retry: false,
      }
    case 'SignatureMismatch':
    case 'ReleaseExtractionFailed':
    case 'ReleaseRejected':
      return { title: text.troubles.badRelease.title, body: text.troubles.badRelease.body, retry: true }
    case 'NeedsNewerApp':
      return { title: text.troubles.needsNewerApp.title, body: text.troubles.needsNewerApp.body, retry: false }
    case 'IdentityMismatch':
      return {
        title: text.troubles.identity.title(distro),
        body: text.troubles.identity.body,
        command: inDistro(target, JOURNAL),
        retry: true,
      }
    case 'LockHeld':
      return { title: text.troubles.lockHeld.title(distro), body: text.troubles.lockHeld.body, retry: true }
    default:
      return { title: troubles.other.title(distro, at), body: troubles.other.body, command: inDistro(target, JOURNAL), retry: true }
  }
}

type Phase = 'idle' | WorkspaceSetup['phase']
type StepState = SetupStepState

/**
 * The setup as the dialog draws it: main's, shown as pressed at once (a press predicts what main does next, until main
 * says), with the form kept on the target it's set up on, and its identity read by the form's own check once it's done.
 */
export const useSetup = (host: WorkspacesHost, flow: Flow) => {
  const told = useWorkspaceSetup(host)
  const [held, setHeld] = useState<{ readonly setup: WorkspaceSetup | null; readonly over: WorkspaceSetup | null } | null>(null)
  const [refused, setRefused] = useState<string | null>(null)
  // What main said last wins over a guess made before it.
  const setup = held !== null && held.over === told ? held.setup : told
  const latest = useRef(flow)
  useEffect(() => {
    latest.current = flow
  })
  // Main moves the target (to althar@host, as it makes that user), or the dialog opens on a setup under way: the form follows.
  // In WSL, the distro being set up is the one picked.
  const synced = useRef('')
  useEffect(() => {
    if (told === null) {
      synced.current = ''
      return
    }
    const key = JSON.stringify(told.target)
    if (synced.current === key) return
    synced.current = key
    const target = told.target
    if (isWslTarget(target)) {
      if (latest.current.method !== 'wsl') latest.current.setMethod('wsl')
      if (latest.current.wsl.picked?.name !== target.distro) latest.current.wsl.pick(target.distro)
      return
    }
    if (JSON.stringify(targetOf(latest.current.ssh.target, latest.current.ssh.options)) !== key)
      latest.current.ssh.reset(target.target, optionsOf(target))
  }, [told])
  // Set up: its identity is read as any host's is, by the form's own check; a distro's, as the user it runs as there.
  const phase: Phase = setup === null ? 'idle' : setup.phase
  useEffect(() => {
    if (phase !== 'done' || told === null) return
    const target = told.target
    const now = latest.current
    if (isWslTarget(target)) {
      if (now.method === 'wsl' && now.wsl.phase === 'idle') now.wsl.check(target)
      return
    }
    if (now.method !== 'ssh') return
    if (now.ssh.phase === 'idle' && now.ssh.target.trim() === target.target) now.ssh.check()
  }, [phase, told, flow.ssh.target, flow.method])

  const predict = (next: WorkspaceSetup | null) => setHeld({ setup: next, over: told })
  const act = (action: SetupAction, next: WorkspaceSetup | null) => {
    predict(next)
    void host.setupAct?.(action).catch(() => setHeld(null))
  }
  // Setup installs althar-host where it always goes, with its own profile: a launcher or profile of the form's isn't used.
  // In WSL, the distro picked, as its default user: setup moves it to the user it makes, where that's root.
  const typed = (): SetupTarget | null => {
    if (flow.method === 'wsl') return flow.wsl.picked === null ? null : { distro: flow.wsl.picked.name }
    const { launcher: _launcher, profile: _profile, ...target } = targetOf(flow.ssh.target, flow.ssh.options)
    return target.target === '' ? null : target
  }
  /** Another server typed, or another distro picked, since it stopped: what was done was done there, so it starts over, here. */
  const movedOn = () => {
    if (setup === null) return false
    const now = typed()
    if (now === null) return false
    return isWslTarget(now)
      ? !isWslTarget(setup.target) || setup.target.distro !== now.distro
      : JSON.stringify(now) !== JSON.stringify(setup.target)
  }
  const start = () => {
    const target = typed()
    if (target === null || host.setUp === undefined) return
    setRefused(null)
    const first = isWslTarget(target) ? `$ wsl --distribution ${target.distro}` : `$ ssh ${target.target}`
    predict({ target, phase: 'running', at: 0, upload: false, madeUser: false, log: [first] })
    void host.setUp(target).catch((error: unknown) => {
      setHeld(null)
      setRefused(workspaceProblem(error))
    })
  }
  const going = (next: Partial<WorkspaceSetup>) =>
    setup === null ? null : { ...setup, phase: 'running' as const, problem: undefined, ...next }

  // Set up, and found: the workspace there must be the one it made. Another (an ssh alias or config reaching elsewhere) isn't it.
  const found = flow.found !== null && 'hostDeviceId' in flow.found ? flow.found : null
  const stranger =
    phase === 'done' &&
    found !== null &&
    (setup?.identity === undefined ||
      found.workspaceId !== setup.identity.workspaceId ||
      found.hostDeviceId !== setup.identity.hostDeviceId)
  const problem = setup?.phase === 'failed' && setup.problem !== undefined ? troubleOf(setup.problem, setup) : null
  const inWsl = setup === null ? flow.method === 'wsl' : isWslTarget(setup.target)
  const target = setup !== null ? targetName(setup.target) : inWsl ? flow.wsl.name : flow.ssh.target.trim()
  const stepState = (step: number): StepState => {
    if (setup === null) return 'later'
    if (step === 5) {
      if (phase !== 'done') return setup.at === 5 && phase === 'failed' ? 'failed' : setup.at === 5 ? 'now' : 'later'
      if (stranger) return 'failed'
      if (flow.stage === 'found' || flow.stage === 'connecting' || flow.stage === 'connected') return 'done'
      if (flow.stage === 'refused') return 'failed'
      return 'now'
    }
    if (step < setup.at || phase === 'done') return 'done'
    if (step > setup.at) return 'later'
    if (phase === 'failed') return 'failed'
    return phase === 'stopped' ? 'later' : 'now'
  }
  return {
    setup,
    phase,
    at: setup?.at ?? 0,
    progress: setup?.progress === undefined || setup.progress.total === 0 ? 0 : Math.min(1, setup.progress.bytes / setup.progress.total),
    megabytes: setup?.progress === undefined ? 0 : Math.round(setup.progress.total / 1_048_576),
    problem,
    /** A setup the main process couldn't start: a target it can't use. */
    refused,
    warning: setup?.linger,
    upload: setup?.upload === true,
    log: setup?.log ?? [],
    host: inWsl ? target : hostOf(target),
    target,
    /** In a distro in WSL on this PC, not on a server. */
    inWsl,
    /** The user it runs as in the distro, where it's said: althar, where Althar made it. */
    login: setup !== null && isWslTarget(setup.target) ? setup.target.user : undefined,
    own: setup?.madeUser === true,
    version: setup?.version,
    hostKey: setup?.hostKey,
    /** Set up, but the workspace its login reaches isn't the one it made. */
    stranger,
    stepState,
    /** Under way, where the form holds still. */
    busy: phase === 'running' || phase === 'reconnecting' || (phase === 'done' && flow.stage === 'checking'),
    start,
    retry: () => (movedOn() ? start() : act('resume', going({}))),
    resume: () => (movedOn() ? start() : act('resume', going({}))),
    send: () => (movedOn() ? start() : act('upload', going({ upload: true }))),
    /** Turns systemd on in the distro and restarts it (or only restarts it), then goes on. */
    systemd: () => act('systemd', going({ systemd: true })),
    trust: () => act('trust', going({ hostKey: undefined })),
    stop: () => act('stop', setup === null ? null : { ...setup, phase: 'stopped' }),
    dismiss: () => act('dismiss', null),
    /** Set up, but its identity couldn't be read: reads it again; the setup itself stands. */
    reread: () => (setup !== null && isWslTarget(setup.target) ? flow.wsl.check(setup.target) : flow.ssh.check()),
  }
}
export type Install = ReturnType<typeof useSetup>

/** The run, step by step: what each did, where it stopped and what to do, and what it ran, to show. */
export function InstallSteps({ install }: { install: Install }) {
  const mb = install.megabytes
  const detail = (index: number, state: StepState) => {
    const facts = install.setup?.facts
    // A server by the target it was reached at; a distro, named in the step already, by the user it runs as there.
    if (index === 0 && state === 'done')
      return install.inWsl ? (install.login === undefined ? null : wslText.setUp.runsAs(install.login)) : install.target
    if (index === 1 && state === 'done' && facts !== undefined)
      return text.facts(facts.arch, Math.round(facts.freeKiB / 1_048_576), install.own)
    if (index === 2 && state === 'now' && install.phase === 'reconnecting') return text.dropped
    if (index === 2 && state === 'now' && install.inWsl && install.upload && mb === 0) return wslText.setUp.copying(device.this)
    if (index === 2 && state === 'now' && mb > 0) {
      const done = Math.round(install.progress * mb)
      return install.upload ? text.sending(device.this, done, mb) : text.downloading(done, mb)
    }
    if (index === 2 && state === 'done' && install.version !== undefined) return text.checked(install.version, install.upload)
    if (index === 4 && state === 'done') return install.inWsl ? wslText.setUp.starts(device.this) : text.starts
    return null
  }
  return (
    <div className={s.install}>
      {install.phase === 'stopped' && (
        <p className={s.resumeNote}>
          <Icon name="info" size={12} />
          {text.stoppedPartway(install.host)}
        </p>
      )}
      <SetupSteps
        label={text.settingUp(install.target)}
        steps={SETUP_STEPS.map((_step, index) => {
          const state = install.stepState(index)
          return {
            label: (install.inWsl ? wslText.setUp.steps(install.target) : text.steps)[index],
            state,
            asks: install.phase === 'trust',
            detail: detail(index, state),
            progress:
              index === 2 && state === 'now' && mb > 0
                ? { fraction: install.progress, paused: install.phase === 'reconnecting' }
                : undefined,
            children: (
              <>
                {state === 'now' && install.phase === 'trust' && install.hostKey !== undefined && (
                  <SetupHostKey kicker={text.firstTime} what={text.isKey(install.host)} fingerprint={install.hostKey.fingerprint}>
                    {inOrder(text.printsKey<ReactNode>(<Code key="keygen">{PRINT_HOST_KEY}</Code>))}
                  </SetupHostKey>
                )}
                {state === 'failed' && install.problem !== null && <Failed problem={install.problem} />}
                {index === 5 && state === 'failed' && install.problem === null && install.phase === 'done' && install.stranger && (
                  <Failed
                    problem={{
                      title: text.stranger.title(install.target),
                      body: text.stranger.body,
                      ...(install.inWsl ? {} : { command: `ssh -G ${install.target} | grep -E '^(user|hostname|port) '` }),
                      retry: true,
                    }}
                  />
                )}
                {index === 5 && state === 'failed' && install.problem === null && install.phase === 'done' && !install.stranger && (
                  <SetupFailed title={text.identityUnread} />
                )}
              </>
            ),
          }
        })}
      />
      {install.warning !== undefined && install.at >= 4 && <LeftToDo command={install.warning} />}
      {install.log.length > 0 && (
        <Disclosure>
          <DisclosureTrigger>
            <button type="button" className={s.more}>
              {text.ran} <Caret />
            </button>
          </DisclosureTrigger>
          <Fold bleed={false}>
            <div className={s.log}>
              <CopyButton value={install.log.join('\n')} tone="onDark" ghost className={s.logCopy} />
              {install.log.map((line, index) => (
                <code key={index}>{line}</code>
              ))}
            </div>
          </Fold>
        </Disclosure>
      )}
    </div>
  )
}

/** Where a step failed, under it: what happened, what to do, and the command that does it. */
function Failed({ problem }: { problem: Trouble }) {
  return <SetupFailed title={problem.title} body={problem.body} command={problem.command} />
}

/** What's still to do on the server once it runs: offered, not waited on, so a quiet ask in ink. */
function LeftToDo({ command }: { command: string }) {
  return (
    <AskCard icon="info" kicker={text.logout.kicker} what={text.logout.what} quiet>
      <span className={s.note}>{text.logout.note}</span>
      <Snippet cmd={command} />
    </AskCard>
  )
}

/** Its buttons, by where the run stands: what the dialog's footer offers. */
export function installActions(install: Install) {
  switch (install.phase) {
    case 'trust':
      return { primary: text.trust, secondary: 'cancel' as const }
    case 'failed':
      return {
        primary:
          install.problem?.other === 'systemd'
            ? wslText.setUp.turnOnSystemd
            : install.problem?.other === 'restart'
              ? wslText.setUp.restart(install.host)
              : install.problem?.retry === true
                ? text.tryAgain
                : null,
        other: install.problem?.other,
        secondary: 'cancel' as const,
      }
    case 'stopped':
      return { primary: text.resume, secondary: 'cancel' as const }
    case 'running':
    case 'reconnecting':
      return { primary: text.inProgress, busy: true, secondary: 'stop' as const }
    default:
      return null
  }
}

/** Set up and found: what it is now, and anything still to do on the server, kept in view as it's named and connected. */
export function InstallDone({ install, shortcut }: { install: Install; shortcut?: string }) {
  return (
    <div className={s.install}>
      <p className={s.doneNote}>
        <span className={s.doneTick}>
          <Icon name="check" size={10} />
        </span>
        {install.inWsl
          ? wslText.setUp.running(install.version, install.host, install.login)
          : text.running(install.version, install.host, install.own, install.warning === undefined)}
      </p>
      {/* A distro's window is a keystroke away from this PC's: the same one that goes between any workspaces. */}
      {install.inWsl && shortcut !== undefined && <p className={s.note}>{wslText.form.opens(device.This, install.host, shortcut)}</p>}
      {install.warning !== undefined && <LeftToDo command={install.warning} />}
    </div>
  )
}

/**
 * A setup going on with its dialog closed, on the window's workspaces chip: where it's got to, and a press brings the dialog
 * back as it is. It's the person's to answer where it waits (its key), red where it stopped on a trouble.
 */
export function SetupChip({ setup, onShow }: { setup: WorkspaceSetup; onShow: () => void }) {
  // A distro by its name, whole (Ubuntu-24.04); a server by its host's first name.
  const inWsl = isWslTarget(setup.target)
  const host = inWsl ? targetName(setup.target) : hostOf(targetName(setup.target))
  const percent =
    setup.progress === undefined || setup.progress.total === 0 ? null : Math.round((100 * setup.progress.bytes) / setup.progress.total)
  const [icon, said, tone] =
    setup.phase === 'done'
      ? (['check', text.chip.ready, 'quiet'] as const)
      : setup.phase === 'failed'
        ? (['problem', text.chip.stopped, 'down'] as const)
        : setup.phase === 'trust'
          ? (['answer', text.chip.needsYou, 'ask'] as const)
          : setup.phase === 'stopped'
            ? (['pause', text.chip.paused, 'quiet'] as const)
            : setup.phase === 'reconnecting'
              ? (['spin', text.chip.reconnecting, 'quiet'] as const)
              : setup.at === 2 && percent !== null
                ? (['spin', text.chip.getting(percent), 'quiet'] as const)
                : (['spin', inWsl ? wslText.setUp.chipAt(host, setup.at) : text.chip.at(setup.at), 'quiet'] as const)
  return (
    <button
      type="button"
      className={workspaces.chip}
      data-setup=""
      data-down={tone === 'down' || undefined}
      data-ask={tone === 'ask' || undefined}
      title={targetName(setup.target)}
      aria-label={text.chip.label(host, said)}
      onClick={onShow}
    >
      {icon === 'spin' ? <Spinner size="small" /> : <Icon name={icon} size={13} className={tone === 'ask' ? s.askIcon : undefined} />}
      <span className={workspaces.chipName}>{inWsl ? host : host.split('.')[0]}</span>
      <span className={tone === 'down' ? workspaces.chipDown : tone === 'ask' ? s.chipAsk : workspaces.chipQuiet}>{said}</span>
    </button>
  )
}
