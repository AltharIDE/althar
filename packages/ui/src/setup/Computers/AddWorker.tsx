import { type ReactNode, useId } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { AskCard } from '../../primitives/Ask/Ask'
import { Button } from '../../primitives/Button/Button'
import { Code } from '../../primitives/Code/Code'
import { CopyButton } from '../../primitives/CopyButton/CopyButton'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { Field } from '../../primitives/Field/Field'
import { Problem } from '../../primitives/Problem/Problem'
import { Segmented } from '../../primitives/Segmented/Segmented'
import { Spinner } from '../../primitives/Spinner/Spinner'
import s from './Computers.module.css'
import { WorkerReachStrip, type WorkerReachView } from './WorkerReachStrip'

/*
 * Add a worker (ADR-103), as easily as connecting a workspace: an SSH address, and Althar installs the worker there as a
 * service, from the signed release, and has the workspace sign its key; or, for a machine without SSH, a one-time code and
 * the one line that takes it. Its steps show as they go, each with what it did, a host key to trust the first time,
 * and where it stopped with what to do. Its last step waits for it to connect, as a worker calls its workspace and not the
 * other way round: where it doesn't, the worker is asked over SSH whether it reaches its workspace, and the step fails there
 * with what it found and what to do, rather than ending done. Once it connects, its projects and agents are picked on
 * its own sheet. With a code, the window can't see the machine: where nothing has used the code in a while, it says the
 * ways a machine reaches its workspace, and the line itself says on the machine why it couldn't.
 *
 * A workspace that takes workers only by its operator's certificates (or an older one) gets the steps by hand, as before.
 */

/**
 * The steps of adding a worker over SSH, in order: a test run, so what would fail a task fails here; then its
 * connection to its workspace, so a worker that can't reach it fails here too.
 */
export const WORKER_STEP_COUNT = 7
/** Its check, a test run: the step a worker that can't run a task stops at. */
const CHECK_STEP = 5
/** Its connection to its workspace: the step it waits at once checked. */
const CONNECT_STEP = 6

/** Where adding a worker over SSH stands, as the window words it. */
export interface WorkerSetupView {
  /** The machine, as the person gave it. */
  name: string
  phase: 'running' | 'trust' | 'enroll' | 'failed' | 'done'
  /**
   * The step it is at, 0 to 6. Done at 5: added, and its check found what stops a task there; done at 6: checked, and
   * waiting for it to connect (`connect`).
   */
  at: number
  /** What step 1 found: Linux · arm64 · 62 GB free. */
  facts?: string | undefined
  /** The release, while it comes: how far, and its size. */
  progress?: { fraction: number; megabytes: number; sending: boolean } | undefined
  version?: string | undefined
  /** Its SSH host key, seen the first time: its fingerprint, and its type (ED25519, ECDSA, RSA) to read it by there. */
  hostKey?: { fingerprint: string; type?: string | undefined } | undefined
  /** Where it stopped: what happened, what to do, and whether trying again can help. */
  problem?: { title: string; body?: string | undefined; command?: string | undefined; retry: boolean } | undefined
  /** What its check found, in a line: Sandbox starts · Claude Code starts. */
  checked?: string | undefined
  /** Its check runs again. */
  checking?: boolean | undefined
  /** Allowing the sandbox is one press here: sudo over SSH, where the login may. */
  canAllow?: boolean | undefined
  /**
   * Checked, and not connected yet: whether it is finding out if the worker reaches its workspace (`reaching`), and what it
   * found, where it should have connected by now and hasn't. A `failed` one fails the step with its words.
   */
  connect?:
    | {
        reaching?: boolean | undefined
        reach?: WorkerReachView | undefined
        /** The step's own line where it failed: It can’t reach This Mac. */
        failed?: string | undefined
      }
    | undefined
}

/** A one-time code for a machine without SSH, and the line that takes it there. A code that runs out is made again by itself. */
export interface WorkerCodeView {
  /** The line to run on the machine; null while it is being made. */
  command: string | null
  failed?: string | null | undefined
  /** Nothing has used the code in a while: the ways a machine reaches its workspace. */
  waited?: WorkerReachView | undefined
}

export interface AddWorkerText {
  title: (workspace: string) => string
  note: string
  overSsh: string
  withCode: string
  address: string
  addressHint: string
  add: string
  cancel: string
  close: string
  steps: (workspace: string) => readonly string[]
  /** Under its last step, while it waits, and while it finds out why. */
  connecting: string
  reaching: (workspace: string) => string
  /** Under the steps, where it couldn't connect: it stays added. */
  staysAdded: string
  sent: (done: number, all: number) => string
  downloading: (done: number, all: number) => string
  checked: (version: string) => string
  enrolled: (workspace: string) => string
  started: string
  firstTime: string
  isThisKey: (name: string) => string
  keyWhere: { before: string; command: (type: string | undefined) => string; after: string }
  trust: string
  again: string
  stop: string
  waiting: string
  codeNote: (workspace: string) => string
  making: string
  checkAgain: string
  checking: string
  allow: string
}

export const addWorkerText: AddWorkerText = {
  title: (workspace) => `Add a worker to ${workspace}`,
  note: 'A Linux computer this workspace runs tasks on, several side by side. Althar installs the worker there, with its agents, as a service that keeps itself up to date.',
  overSsh: 'Over SSH',
  withCode: 'With a code',
  address: 'SSH address',
  addressHint: 'As you would type it after ssh: a name from your SSH config, or user@host.',
  add: 'Add worker',
  cancel: 'Cancel',
  close: 'Close',
  steps: (workspace) => [
    'Reach the machine',
    'Look it over',
    'Install the worker',
    `Enroll it with ${workspace}`,
    'Start its service',
    'Check it can run a task',
    `Connect to ${workspace}`,
  ],
  connecting: 'Waiting for it to connect',
  reaching: (workspace) => `Not connected yet: checking whether it reaches ${workspace}`,
  staysAdded: 'It stays added, and connects by itself once it can.',
  sent: (done, all) => `Sending from this computer · ${done} of ${all} MB`,
  downloading: (done, all) => `Downloading · ${done} of ${all} MB`,
  checked: (version) => `${version}, signature checked`,
  enrolled: (workspace) => `Signed by ${workspace}`,
  started: 'Starts with the machine, updates as it connects',
  firstTime: 'First time on this machine',
  isThisKey: (name) => `Is this ${name}’s key?`,
  keyWhere: {
    before: 'On the machine, ',
    // The file of the type the machine offered: ed25519 where it has one, else ECDSA or RSA.
    command: (type) => `ssh-keygen -lf /etc/ssh/ssh_host_${type === 'ECDSA' ? 'ecdsa' : type === 'RSA' ? 'rsa' : 'ed25519'}_key.pub`,
    after: ' prints it.',
  },
  trust: 'Trust and go on',
  again: 'Try again',
  stop: 'Stop',
  waiting: 'Waiting for it to connect…',
  codeNote: (workspace) => `Run this on the machine. It installs the worker and enrolls it with ${workspace}. The code works once.`,
  making: 'Making a code…',
  checkAgain: 'Check again',
  checking: 'Checking…',
  allow: 'Allow with sudo',
}

export interface AddWorkerDialogProps {
  /** The workspace it joins, by name. */
  workspace: string
  way: 'ssh' | 'code'
  onWay: (way: 'ssh' | 'code') => void
  /** This Althar can reach the person's SSH keys; a Flatpak's can't, and adds with a code only. */
  ssh?: boolean | undefined
  address: string
  onAddress: (value: string) => void
  /** What is wrong with the address, at its field. */
  addressError?: string | null | undefined
  onAdd: () => void
  /** Adding it over SSH, once started. */
  setup: WorkerSetupView | null
  onTrust: () => void
  onAgain: () => void
  onStop: () => void
  /** Its check again, once added; and allowing its sandbox where only root may, with sudo over SSH. */
  onCheckWorker?: (() => void) | undefined
  /** Asks the worker again whether it reaches its workspace, where it hasn't connected. */
  onReach?: (() => void) | undefined
  onAllow?: (() => void) | undefined
  /** The code, while that way is chosen. */
  code: WorkerCodeView | null
  /** No release can add a worker yet: said in place of both ways, until a setup has started. */
  unavailable?: { title: string; body?: string | undefined } | null | undefined
  /** Asks again whether one can, or for the code where it couldn't be given. */
  onCheck?: (() => void) | undefined
  /** Check again is pressed and not yet answered. */
  checking?: boolean | undefined
  onClose: () => void
  /**
   * At its foot, over SSH: reaching the workspace through Althar's relay from another network, where it isn't yet (RelayOffer).
   * Not with a code, which a worker uses at the workspace's own address.
   */
  relay?: ReactNode
  text?: Partial<AddWorkerText> | undefined
}

type StepState = 'done' | 'now' | 'failed' | 'later'

/** Add a worker: over SSH, as it goes; or with a code. */
export function AddWorkerDialog({
  workspace,
  way,
  onWay,
  ssh = true,
  address,
  onAddress,
  addressError,
  onAdd,
  setup,
  onTrust,
  onAgain,
  onStop,
  onCheckWorker,
  onAllow,
  onReach,
  code,
  unavailable,
  onCheck,
  checking = false,
  onClose,
  relay,
  text,
}: AddWorkerDialogProps) {
  const t = { ...addWorkerText, ...text }
  const field = useId()
  const hint = useId()
  const going = setup !== null && setup.phase !== 'failed' && setup.phase !== 'done'
  // Added, and its check found what stops a task there: what to do about it.
  const unready = setup !== null && setup.phase === 'done' && setup.at <= CHECK_STEP
  // Checked, and its way back found wanting: it stays added, and Check again asks it again.
  const unreached = setup !== null && setup.phase === 'done' && setup.at >= CONNECT_STEP && setup.connect?.failed !== undefined
  const chosen = ssh ? way : 'code'
  const blocked = setup === null && unavailable != null
  const checkAgain = onCheck !== undefined && (
    <Button variant="signal" onClick={onCheck} disabled={checking}>
      {checking ? t.checking : t.checkAgain}
    </Button>
  )
  const actions = blocked ? (
    <>
      <Button onClick={onClose}>{t.close}</Button>
      {checkAgain}
    </>
  ) : chosen === 'code' && code?.failed != null ? (
    <>
      <Button onClick={onClose}>{t.close}</Button>
      {checkAgain}
    </>
  ) : chosen === 'code' ? (
    <Button onClick={onClose}>{t.close}</Button>
  ) : setup === null ? (
    <>
      <Button onClick={onClose}>{t.cancel}</Button>
      <Button variant="signal" type="submit" disabled={address.trim() === ''}>
        {t.add}
      </Button>
    </>
  ) : setup.phase === 'trust' ? (
    <>
      <Button onClick={onStop}>{t.stop}</Button>
      <Button variant="signal" onClick={onTrust}>
        {t.trust}
      </Button>
    </>
  ) : unreached ? (
    <>
      <Button onClick={onClose}>{t.close}</Button>
      {onReach !== undefined && (
        <Button variant="signal" onClick={onReach} disabled={setup.connect?.reaching === true}>
          {setup.connect?.reaching === true ? t.checking : t.checkAgain}
        </Button>
      )}
    </>
  ) : unready ? (
    <>
      <Button onClick={onClose}>{t.close}</Button>
      {onCheckWorker !== undefined && (
        <Button variant={setup.canAllow === true ? 'default' : 'signal'} onClick={onCheckWorker} disabled={setup.checking === true}>
          {setup.checking === true ? t.checking : t.checkAgain}
        </Button>
      )}
      {setup.canAllow === true && onAllow !== undefined && (
        <Button variant="signal" onClick={onAllow} disabled={setup.checking === true}>
          {t.allow}
        </Button>
      )}
    </>
  ) : setup.phase === 'failed' ? (
    <>
      <Button onClick={onClose}>{t.close}</Button>
      {setup.problem?.retry !== false && (
        <Button variant="signal" onClick={onAgain}>
          {t.again}
        </Button>
      )}
    </>
  ) : (
    <Button onClick={going ? onStop : onClose}>{going ? t.stop : t.close}</Button>
  )
  return (
    <Dialog
      title={t.title(workspace)}
      description={setup === null ? t.note : undefined}
      onClose={onClose}
      holding={going}
      // What it found of its way back runs long: higher, its buttons kept in sight.
      tall={
        (chosen === 'ssh' && setup?.phase === 'done' && setup.connect?.reach !== undefined) ||
        (chosen === 'code' && code?.waited !== undefined)
      }
      {...(chosen === 'ssh' && setup === null && !blocked ? { onSubmit: onAdd } : {})}
      actions={actions}
      width={520}
    >
      <div className={s.adding}>
        {blocked && (
          <span className={s.stopped} aria-live="polite">
            <Problem as="span" size="small">
              {unavailable.title}
            </Problem>
            {unavailable.body !== undefined && <span className={s.addressHint}>{unavailable.body}</span>}
          </span>
        )}
        {setup === null && ssh && !blocked && (
          <Segmented
            label={t.title(workspace)}
            options={[
              { value: 'ssh', label: t.overSsh },
              { value: 'code', label: t.withCode },
            ]}
            value={chosen}
            onChange={onWay}
          />
        )}
        {chosen === 'ssh' && setup === null && !blocked && (
          <div className={s.addressRow}>
            <label htmlFor={field} className={s.addressLabel}>
              {t.address}
            </label>
            <Field
              id={field}
              className={s.address}
              value={address}
              onChange={(event) => onAddress(event.target.value)}
              placeholder="build@build-box"
              spellCheck={false}
              autoCapitalize="off"
              autoCorrect="off"
              // oxlint-disable-next-line jsx-a11y/no-autofocus -- the one thing to type, as the dialog opens.
              autoFocus
              invalid={addressError != null}
              aria-describedby={hint}
            />
            {addressError != null ? (
              <Problem as="span" size="small" id={hint}>
                {addressError}
              </Problem>
            ) : (
              <span id={hint} className={s.addressHint}>
                {t.addressHint}
              </span>
            )}
          </div>
        )}
        {chosen === 'ssh' && setup !== null && <WorkerSteps setup={setup} workspace={workspace} t={t} />}
        {chosen === 'ssh' && setup !== null && setup.phase === 'done' && setup.connect?.reach !== undefined && (
          <WorkerReachStrip reach={setup.connect.reach} />
        )}
        {unreached && <span className={s.addressHint}>{t.staysAdded}</span>}
        {chosen === 'code' && !blocked && <WorkerCode code={code} workspace={workspace} t={t} />}
        {chosen === 'ssh' && relay}
      </div>
    </Dialog>
  )
}

/** Adding a worker over SSH, a step a line: what each did, the host key to trust, and where it stopped. */
function WorkerSteps({ setup, workspace, t }: { setup: WorkerSetupView; workspace: string; t: AddWorkerText }) {
  const labels = t.steps(workspace)
  // Checked, it waits to connect: failed only where it found it can't reach its workspace.
  const connecting = setup.phase === 'done' && setup.at >= CONNECT_STEP
  const unreached = connecting && setup.connect?.failed !== undefined
  const stateOf = (index: number): StepState =>
    index < Math.min(setup.at, CONNECT_STEP) || (setup.phase === 'done' && index > setup.at && index < CONNECT_STEP)
      ? 'done'
      : index === Math.min(setup.at, CONNECT_STEP)
        ? connecting
          ? unreached
            ? 'failed'
            : 'now'
          : setup.phase === 'failed' || (setup.phase === 'done' && setup.checking !== true)
            ? 'failed'
            : 'now'
        : 'later'
  const detail = (index: number, state: StepState) => {
    // Stopped at its last step: what that found takes the room; the ticks say enough of the rest.
    if (unreached && index < CONNECT_STEP) return null
    if (index === CONNECT_STEP && state === 'now') return setup.connect?.reaching === true ? t.reaching(workspace) : t.connecting
    if (index === 0 && state === 'done') return setup.name
    if (index === 1 && state === 'done') return setup.facts ?? null
    if (index === 2 && state === 'now' && setup.progress !== undefined && setup.progress.megabytes > 0) {
      const done = Math.round(setup.progress.fraction * setup.progress.megabytes)
      return setup.progress.sending ? t.sent(done, setup.progress.megabytes) : t.downloading(done, setup.progress.megabytes)
    }
    if (index === 2 && state === 'done' && setup.version !== undefined) return t.checked(setup.version)
    if (index === 3 && state === 'done') return t.enrolled(workspace)
    if (index === 4 && state === 'done') return t.started
    if (index === 5 && state === 'done') return setup.checked ?? null
    return null
  }
  return (
    <div className={s.install}>
      <ol className={s.installSteps} aria-live="polite" aria-label={t.title(workspace)}>
        {labels.map((label, index) => {
          const state = stateOf(index)
          const said = detail(index, state)
          return (
            <li key={label} data-state={state}>
              <span className={s.tick}>
                {state === 'done' ? (
                  <Icon name="check" size={10} />
                ) : state === 'failed' ? (
                  <Icon name="close" size={10} />
                ) : state === 'now' && setup.phase === 'trust' ? (
                  <Icon name="lock" size={10} />
                ) : state === 'now' ? (
                  <Spinner size="small" />
                ) : null}
              </span>
              <span className={s.installWords}>
                <span className={s.installLabel}>{label}</span>
                {said !== null && <span className={s.installDetail}>{said}</span>}
                {index === 2 && state === 'now' && setup.progress !== undefined && setup.progress.megabytes > 0 && (
                  <span className={s.bar}>
                    <span style={{ transform: `scaleX(${setup.progress.fraction})` }} />
                  </span>
                )}
                {state === 'now' && setup.phase === 'trust' && setup.hostKey !== undefined && (
                  <AskCard icon="lock" kicker={t.firstTime} what={t.isThisKey(setup.name)} className={s.ask}>
                    <span className={s.fingerprint}>
                      <code>{setup.hostKey.fingerprint}</code>
                      <CopyButton value={setup.hostKey.fingerprint} ghost />
                    </span>
                    <span className={s.addressHint}>
                      {t.keyWhere.before}
                      <Code>{t.keyWhere.command(setup.hostKey.type)}</Code>
                      {t.keyWhere.after}
                    </span>
                  </AskCard>
                )}
                {state === 'failed' && index === CONNECT_STEP && setup.connect?.failed !== undefined && (
                  <span className={s.stopped}>
                    <Problem as="span" size="small">
                      {setup.connect.failed}
                    </Problem>
                  </span>
                )}
                {state === 'failed' && index !== CONNECT_STEP && setup.problem !== undefined && (
                  <span className={s.stopped}>
                    <Problem as="span" size="small">
                      {setup.problem.title}
                    </Problem>
                    {setup.problem.body !== undefined && <span className={s.addressHint}>{setup.problem.body}</span>}
                    {setup.problem.command !== undefined && (
                      <span className={s.lineToRun}>
                        <Code className={s.lineToRunText}>{setup.problem.command}</Code>
                        <CopyButton value={setup.problem.command} ghost />
                      </span>
                    )}
                  </span>
                )}
              </span>
            </li>
          )
        })}
      </ol>
    </div>
  )
}

/** The one-time code's way: the line to run on the machine. */
function WorkerCode({ code, workspace, t }: { code: WorkerCodeView | null; workspace: string; t: AddWorkerText }) {
  if (code?.failed != null)
    return (
      <Problem as="div" size="small">
        {code.failed}
      </Problem>
    )
  return (
    <div className={s.codeWay}>
      <span className={s.addressHint}>{t.codeNote(workspace)}</span>
      {code?.command == null ? (
        <span className={s.making}>
          <Spinner size="small" />
          {t.making}
        </span>
      ) : (
        <>
          <span className={s.lineToRun}>
            <Code className={s.codeLine}>{code.command}</Code>
            <CopyButton value={code.command} ghost />
          </span>
          <span className={s.making} aria-live="polite">
            <Spinner size="small" />
            {t.waiting}
          </span>
          {code.waited !== undefined && <WorkerReachStrip reach={code.waited} />}
        </>
      )}
    </div>
  )
}
