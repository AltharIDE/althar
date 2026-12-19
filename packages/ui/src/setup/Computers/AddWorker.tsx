import type { ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import { Button } from '../../primitives/Button/Button'
import { Code } from '../../primitives/Code/Code'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { Problem } from '../../primitives/Problem/Problem'
import { Spinner } from '../../primitives/Spinner/Spinner'
import { SetupBoard, type SetupStage } from '../SetupWalk/SetupBoard'
import { SetupField, SetupMethod } from '../SetupWalk/SetupFields'
import { SetupCommand, SetupFailed, SetupHostKey, type SetupStep, type SetupStepState, SetupSteps } from '../SetupWalk/SetupSteps'
import s from './Computers.module.css'
import { WorkerReachStrip, type WorkerReachView } from './WorkerReachStrip'

/*
 * Add a worker (ADR-103), the same walk as connecting a workspace: the workspace and the new worker joined by a line drawn as
 * the connection stands, the worker's card filling in as its address is typed and it's reached. An SSH address, and
 * Althar installs the worker there as a service, from the signed release, and has the workspace sign its key; or, for a
 * machine without SSH, a one-time code and the one line that takes it. Its steps show as they go, each with what it
 * did, a host key to trust the first time, and where it stopped with what to do. Its last step waits for it to
 * connect, as a worker calls its workspace and not the other way round: where it doesn't, the worker is asked over SSH
 * whether it reaches its workspace, and the step fails there with what it found and what to do, rather than ending done.
 * Once it connects, its projects and agents are picked on its own sheet. With a code, the window can't see the
 * machine: where nothing has used the code in a while, it says the ways a machine reaches its workspace, and the line
 * itself says on the machine why it couldn't.
 *
 * A workspace that takes workers only by its operator's certificates (or an older one) gets the steps by hand, drawn the
 * same way (`AddWorkerByHandDialog`).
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
  /** Where it is reached, as an address: user@host, as given or as the worker's own user once Althar made one. */
  address?: string | undefined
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

const said = words.kit.setup.addWorker

/** The file of the type the machine offered: ed25519 where it has one, else ECDSA or RSA. */
const keyCommand = (type: string | undefined) =>
  `ssh-keygen -lf /etc/ssh/ssh_host_${type === 'ECDSA' ? 'ecdsa' : type === 'RSA' ? 'rsa' : 'ed25519'}_key.pub`

/** Its words, and the machine's own command that prints its key, which is the same in every language. */
export type AddWorkerText = Words['kit']['setup']['addWorker'] & {
  keyWhere: { command: (type: string | undefined) => string }
}

export const addWorkerText: AddWorkerText = {
  ...said,
  keyWhere: {
    ...said.keyWhere,
    command: keyCommand,
  },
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
      description={setup === null && !blocked ? t.note : undefined}
      onClose={onClose}
      holding={going}
      // Its steps, or what it found of its way back: higher, its buttons kept in sight.
      tall={(chosen === 'ssh' && setup !== null) || (chosen === 'code' && code?.waited !== undefined)}
      {...(chosen === 'ssh' && setup === null && !blocked ? { onSubmit: onAdd } : {})}
      actions={actions}
      width={660}
    >
      <div className={s.adding}>
        <SetupBoard
          stage={stageOf({ chosen, blocked, setup, address, addressError, code, unready, unreached })}
          how={chosen === 'ssh' ? 'ssh' : 'https'}
          here={{ icon: 'house', name: workspace, where: t.workspaceLine }}
          there={workerCard({ chosen, setup, address, t })}
        />
        {blocked && (
          <span className={s.stopped} aria-live="polite">
            <Problem as="span" size="small">
              {unavailable.title}
            </Problem>
            {unavailable.body !== undefined && <span className={s.addressHint}>{unavailable.body}</span>}
          </span>
        )}
        {setup === null && ssh && !blocked && (
          <SetupMethod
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
          <SetupField
            label={t.address}
            help={t.addressHint}
            problem={addressError}
            mono
            value={address}
            onChange={(event) => onAddress(event.target.value)}
            placeholder={t.addressPlaceholder}
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            autoComplete="off"
            // oxlint-disable-next-line jsx-a11y/no-autofocus -- the one thing to type, as the dialog opens.
            autoFocus
          />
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

/** The host in an address: build-box, of build@build-box:2222. */
const hostOf = (address: string) => {
  const rest =
    address
      .trim()
      .replace(/^ssh\s+/u, '')
      .split('@')
      .at(-1) ?? ''
  return rest.startsWith('[') ? rest.slice(0, rest.indexOf(']') + 1) : (rest.split(':')[0] ?? '')
}

/** How the line between the workspace and the worker stands: drafted, being set up, waiting for it to call, or broken. */
const stageOf = ({
  chosen,
  blocked,
  setup,
  address,
  addressError,
  code,
  unready,
  unreached,
}: {
  chosen: 'ssh' | 'code'
  blocked: boolean
  setup: WorkerSetupView | null
  address: string
  addressError: string | null | undefined
  code: WorkerCodeView | null
  unready: boolean
  unreached: boolean
}): SetupStage => {
  if (blocked) return 'empty'
  if (chosen === 'code') return code?.failed != null ? 'refused' : code?.command == null ? 'draft' : 'connecting'
  if (setup === null) return addressError != null ? 'refused' : address.trim() === '' ? 'empty' : 'draft'
  if (unready) return setup.checking === true ? 'checking' : 'refused'
  if (setup.phase === 'failed' || unreached) return 'refused'
  if (setup.phase === 'trust') return 'draft'
  // Started and checked: it calls its workspace now.
  if (setup.phase === 'done') return 'connecting'
  return 'checking'
}

/** The worker as far as it's known: its host and address as typed, inked once it's reached. */
const workerCard = ({
  chosen,
  setup,
  address,
  t,
}: {
  chosen: 'ssh' | 'code'
  setup: WorkerSetupView | null
  address: string
  t: AddWorkerText
}) => {
  if (chosen === 'code')
    return { icon: 'worker' as const, name: t.newWorker, unnamed: true, where: t.fromCode, nowhere: true, found: false }
  const name = setup?.name ?? hostOf(address)
  const where = setup === null ? address.trim() : setup.address
  return {
    icon: 'worker' as const,
    name: name === '' ? t.newWorker : name,
    unnamed: name === '',
    ...(where === undefined ? {} : { where: where === '' ? t.noAddress : where, nowhere: where === '' }),
    found: setup !== null && setup.at > 0,
  }
}

/** Adding a worker over SSH, a step a line: what each did, the host key to trust, and where it stopped. */
function WorkerSteps({ setup, workspace, t }: { setup: WorkerSetupView; workspace: string; t: AddWorkerText }) {
  const labels = t.steps(workspace)
  // Checked, it waits to connect: failed only where it found it can't reach its workspace.
  const connecting = setup.phase === 'done' && setup.at >= CONNECT_STEP
  const unreached = connecting && setup.connect?.failed !== undefined
  const stateOf = (index: number): SetupStepState =>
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
  const coming = setup.progress !== undefined && setup.progress.megabytes > 0 ? setup.progress : undefined
  const detail = (index: number, state: SetupStepState) => {
    // Stopped at its last step: what that found takes the room; the ticks say enough of the rest.
    if (unreached && index < CONNECT_STEP) return null
    if (index === CONNECT_STEP && state === 'now') return setup.connect?.reaching === true ? t.reaching(workspace) : t.connecting
    // Reaching it: the drawing says where.
    if (index === 1 && state === 'done') return setup.facts ?? null
    if (index === 2 && state === 'now' && coming !== undefined) {
      const done = Math.round(coming.fraction * coming.megabytes)
      return coming.sending ? t.sent(done, coming.megabytes) : t.downloading(done, coming.megabytes)
    }
    if (index === 2 && state === 'done' && setup.version !== undefined) return t.checked(setup.version)
    if (index === 3 && state === 'done') return t.enrolled(workspace)
    if (index === 4 && state === 'done') return t.started
    if (index === 5 && state === 'done') return setup.checked ?? null
    return null
  }
  const under = (index: number, state: SetupStepState) => {
    if (state === 'now' && setup.phase === 'trust' && setup.hostKey !== undefined)
      return (
        <SetupHostKey kicker={t.firstTime} what={t.isThisKey(setup.name)} fingerprint={setup.hostKey.fingerprint}>
          {t.keyWhere.before}
          <Code>{t.keyWhere.command(setup.hostKey.type)}</Code>
          {t.keyWhere.after}
        </SetupHostKey>
      )
    if (state === 'failed' && index === CONNECT_STEP && setup.connect?.failed !== undefined)
      return <SetupFailed title={setup.connect.failed} />
    if (state === 'failed' && index !== CONNECT_STEP && setup.problem !== undefined)
      return <SetupFailed title={setup.problem.title} body={setup.problem.body} command={setup.problem.command} />
    return null
  }
  const steps = labels.map((label, index): SetupStep => {
    const state = stateOf(index)
    return {
      label,
      state,
      asks: setup.phase === 'trust',
      detail: detail(index, state),
      progress: index === 2 && state === 'now' && coming !== undefined ? { fraction: coming.fraction } : undefined,
      children: under(index, state),
    }
  })
  return <SetupSteps label={t.title(workspace)} steps={steps} />
}

/** The one-time code's way: the line to run on the machine, and the wait for it to call its workspace. */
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
          <SetupCommand command={code.command} />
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
