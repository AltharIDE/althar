import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from 'react'
import { flushSync } from 'react-dom'
import { chord, keys } from '@althar/ui/foundations'
import { inOrder } from '@althar/ui/lib'
import { Button, Code, CopyButton, Dialog, Field, Problem, Spinner } from '@althar/ui/primitives'
import { words } from '@althar/words'

import { isWslTarget, type CheckedWorkspace, type WorkspacesHost, type SshWorkspaceTarget } from '../../../workspaces/workspaces'
import { device } from '../../shared/words/device'
import { Distros, WslDetail, wslLine } from './Distros'
import {
  Board,
  CodeField,
  HostField,
  LaterProblem,
  MethodSwitch,
  NameField,
  Options,
  PAIR_COMMAND,
  Routes,
  WSL,
  type Route,
  type View,
} from './Drawing'
import { type ExperimentalStore, useExperimental } from './experimental'
import { InstallDone, installActions, InstallSteps, useSetup } from './SetUp'
import { useFlow } from './useFlow'
import { workspaceProblem, nameFrom } from './useWorkspaces'
import { wslText } from './useWsl'
import s from './Workspaces.module.css'
import c from './Connect.module.css'

/*
 * Connecting a workspace, drawn: this computer and the workspace joined by a line drawn as the connection stands, the workspace's
 * card filling in as it's typed and found. Over SSH, the host is checked first (read-only, and cancelled by any
 * edit), then its identity shows with the line that compares it on the host, then its name, which starts as the
 * host's until it is typed; or a pairing code reads where it leads. Connecting saves it and opens its window.
 *
 * A first workspace opens on what a workspace is, then how to set one up: over SSH, where Althar installs althar-host as a run
 * of steps (SetUp.tsx), or with a pairing code from a server set up by hand. On a PC, a distro in WSL is a way too, first
 * and chosen as the dialog opens where the PC has one that can be a workspace: picked, Althar sets it up by the same run of
 * steps, through wsl.exe, and it opens under the distro's name.
 */

export type Phase = 'idle' | 'checking' | 'checked' | 'refused' | 'connecting'
export interface Options {
  readonly profile: string
  readonly launcher: string
  readonly config: string
  readonly port: string
}
export const NO_OPTIONS: Options = { profile: '', launcher: '', config: '', port: '' }
export const optionsOf = (ssh: SshWorkspaceTarget): Options => ({
  profile: ssh.profile ?? '',
  launcher: ssh.launcher ?? '',
  config: ssh.configFile ?? '',
  port: ssh.port === undefined ? '' : String(ssh.port),
})
export const targetOf = (host: string, options: Options): SshWorkspaceTarget => ({
  target: host.trim(),
  ...(options.profile.trim() === '' ? {} : { profile: options.profile.trim() }),
  ...(options.launcher.trim() === '' ? {} : { launcher: options.launcher.trim() }),
  ...(options.config.trim() === '' ? {} : { configFile: options.config.trim() }),
  ...(options.port.trim() === '' ? {} : { port: Number(options.port.trim()) }),
})

const text = words.app.connections.connectWorkspace

/** Prints a workspace's identity on its host: a command, not words. */
const STATUS_COMMAND = 'althar-host status'

/** What goes between workspaces' windows, said where a distro's opens in a window of its own. */
const BETWEEN = chord(keys.mod, keys.shift, 'H')

/** A check main cancelled because a newer one replaced it: no problem to show. Main says it in the window's language. */
const cancelled = (said: string) => said === words.main.app.workspaceProcess.cancelled

/** The connection form's work: the host and its options, a check, and connecting under a name. */
export const useConnect = (workspaces: WorkspacesHost, onDone?: () => void, start?: { target?: string; options?: Options }) => {
  const [target, setTargetNow] = useState(start?.target ?? '')
  const [options, setOptionsNow] = useState<Options>(start?.options ?? NO_OPTIONS)
  const [name, setNameNow] = useState('')
  const [named, setNamed] = useState(false)
  const [phase, setPhase] = useState<Phase>('idle')
  const [checked, setChecked] = useState<CheckedWorkspace | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const generation = useRef(0)
  const live = useRef(true)
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
      void workspaces.cancelCheck().catch(() => undefined)
    }
  }, [workspaces])
  const edited = () => {
    generation.current++
    setChecked(null)
    setProblem(null)
    setPhase('idle')
    void workspaces.cancelCheck().catch(() => undefined)
  }
  /** Checks the host; `then` hears what it found, if the form is still as it was checked. */
  const check = useCallback(
    (then?: (checked: CheckedWorkspace) => void) => {
      const host = target.trim()
      if (host === '') return
      const at = ++generation.current
      setPhase('checking')
      setProblem(null)
      setChecked(null)
      if (!named) setNameNow(nameFrom(host))
      void workspaces
        .inspect(targetOf(host, options))
        .then((value) => {
          if (!live.current || generation.current !== at) return
          setChecked(value)
          setPhase('checked')
          then?.(value)
        })
        .catch((error: unknown) => {
          if (!live.current || generation.current !== at) return
          const said = workspaceProblem(error)
          if (cancelled(said)) return setPhase('idle')
          setProblem(said)
          setPhase('refused')
        })
    },
    [workspaces, named, options, target],
  )
  return {
    target,
    options,
    name,
    phase,
    checked,
    problem,
    check,
    setTarget: (value: string) => {
      edited()
      setTargetNow(value)
      if (!named) setNameNow(nameFrom(value))
    },
    setOption: (key: keyof Options, value: string) => {
      edited()
      setOptionsNow((was) => ({ ...was, [key]: value }))
    },
    setName: (value: string) => {
      setNamed(true)
      setNameNow(value)
    },
    /** Back to the settings given, as they were. */
    reset: (host: string, given: Options) => {
      edited()
      setTargetNow(host)
      setOptionsNow(given)
    },
    connect: () => {
      if (checked === null || name.trim() === '') return
      // An edit or a switch away abandons it: what it comes to then is no longer this form's.
      const at = generation.current
      setPhase('connecting')
      setProblem(null)
      void workspaces
        .connect(checked.checkId, name)
        .then(() => {
          if (live.current && generation.current === at) onDone?.()
        })
        .catch((error: unknown) => {
          if (!live.current || generation.current !== at) return
          setProblem(workspaceProblem(error))
          setPhase('refused')
          setChecked(null)
        })
    },
  }
}
export type Connecting = ReturnType<typeof useConnect>

/** The connection options, for a host that needs them. */
export function OptionFields({ form, className }: { form: Connecting; className?: string }) {
  const id = useId()
  const row = (key: keyof Options, label: string, hint: string) => (
    <label className={s.option} htmlFor={`${id}-${key}`}>
      <span>{label}</span>
      <Field
        id={`${id}-${key}`}
        value={form.options[key]}
        placeholder={hint}
        spellCheck={false}
        autoComplete="off"
        maxLength={key === 'port' ? 5 : 4096}
        inputMode={key === 'port' ? 'numeric' : undefined}
        onChange={(event) => form.setOption(key, event.currentTarget.value)}
      />
    </label>
  )
  return (
    <div className={className ?? s.options}>
      {row('port', text.options.port, '22')}
      {row('config', text.options.config, text.options.configHint)}
      {row('profile', text.options.profile, text.options.profileHint)}
      {row('launcher', text.options.launcher, 'althar-host')}
    </div>
  )
}

/** A workspace's identity, whole, with Copy: what `althar-host status` prints on its host. */
export function Identity({ workspaceId }: { workspaceId: string }) {
  return (
    <div className={s.identity}>
      <code className={s.workspaceId}>{workspaceId}</code>
      <CopyButton value={workspaceId} className={s.copy} />
    </div>
  )
}

/** A refused check or connection, under what it was about. */
export function Refusal({ problem, id }: { problem: string; id?: string }) {
  return (
    <Problem size="small" id={id}>
      {problem}
    </Problem>
  )
}

/** Work under way, with what it is. */
export function Working({ children }: { children: string }) {
  return (
    <output className={s.working}>
      <Spinner size="small" />
      {children}
    </output>
  )
}

/**
 * One page of the dialog becoming another as a morph: the dialog takes its new height, the drawing and its cards move
 * with it, and what's under the drawing crosses over (Connect.module.css names each). At once where motion is reduced.
 */
const morph = (change: () => void) => {
  if (typeof document.startViewTransition !== 'function' || matchMedia('(prefers-reduced-motion: reduce)').matches) return change()
  document.startViewTransition(() => flushSync(change))
}

export function ConnectWorkspace({
  workspaces,
  first = false,
  onClose,
  onHide = onClose,
  said,
  accounts = false,
}: {
  workspaces: WorkspacesHost
  /** Where Workspaces being experimental is kept as said, once for every window. Without it, it isn't said. */
  said?: ExperimentalStore | undefined
  /** Whether the person's Althar account is on (its feature flag, off until accounts ship): only then is the relay said. */
  accounts?: boolean
  /** The person's first workspace: it opens on what a workspace is. */
  first?: boolean
  onClose: () => void
  /** Closed while a workspace is being set up: the setup goes on, on the window's workspaces chip. */
  onHide?: () => void
}) {
  const finished = useRef(() => {})
  const experimental = useExperimental(said, c.experimental)
  const flow = useFlow(workspaces, () => finished.current())
  // Said only while the person's Althar account is on (its feature flag), as the relay's other offers are.
  const relayed = accounts && flow.pair.info?.relayed === true
  const install = useSetup(workspaces, flow)
  useEffect(() => {
    finished.current = () => {
      if (install.setup !== null) install.dismiss()
      onClose()
    }
  })
  const [view, setView] = useState<View>(first ? 'intro' : 'form')
  const [route, setRoute] = useState<Route>('ssh')
  const [routed, setRouted] = useState(false)
  // Came through setting up over SSH, or opened on a setup under way: Althar installs it there, as a run of steps.
  const [chose, setChose] = useState(false)
  // The first field takes the keys as the dialog opens; a method chosen after keeps focus on its switch.
  const [switched, setSwitched] = useState(false)
  // On a PC: WSL is a way in, and the easiest where it has a distro that can be a workspace.
  const onPc = workspaces.wsl !== undefined
  const easiest = onPc && flow.wsl.usable.length > 0
  // Althar sets it up itself, as a run of steps: over SSH, as chosen, or in a distro, always.
  const installs = (chose || install.setup !== null || flow.method === 'wsl') && workspaces.setUp !== undefined
  const sets = flow.method === 'ssh' || flow.method === 'wsl'
  // Opened on a setup under way: it opens where that got to, on its way.
  const under = install.setup === null ? null : isWslTarget(install.setup.target) ? 'wsl' : 'ssh'
  useEffect(() => {
    if (under === null) return
    setView('form')
    if (flow.method !== under) flow.setMethod(under)
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- once a setup is known, not on every change of the form
  }, [under])
  // WSL's distros read, with one that can be a workspace: it's the way chosen, until the person chooses, or types.
  const offered = useRef(false)
  useEffect(() => {
    if (offered.current || !easiest) return
    offered.current = true
    if (!routed) setRoute('wsl')
    if (view === 'form' && !switched && under === null && flow.stage === 'empty') flow.setMethod('wsl')
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- once, as its distros are first read
  }, [easiest])
  // Running, or set up and found to be another workspace than the one it made: the setup's own buttons, not Connect.
  const running = view === 'form' && installs && sets && (flow.found === null || install.stranger)
  const installing = running && install.phase !== 'idle'
  const stage = !installing
    ? view === 'form'
      ? flow.stage
      : view
    : install.phase === 'failed' || (install.phase === 'done' && (flow.stage === 'refused' || install.stranger))
      ? 'refused'
      : install.phase === 'running' || install.phase === 'reconnecting' || install.phase === 'done'
        ? 'checking'
        : 'draft'
  const go = () => {
    if (view === 'intro') return morph(() => setView('setup'))
    if (view === 'setup')
      return morph(() => {
        flow.setMethod(route)
        setChose(route === 'ssh')
        setView('form')
      })
    if (running) {
      if (install.phase === 'idle') return flow.method === 'wsl' && flow.wsl.action === 'look' ? flow.wsl.lookAgain() : install.start()
      if (install.phase === 'failed' && (install.problem?.other === 'systemd' || install.problem?.other === 'restart'))
        return install.systemd()
      if (install.phase === 'failed' && install.problem?.retry === true) return install.retry()
      if (install.phase === 'trust') return install.trust()
      if (install.phase === 'stopped') return install.resume()
      if (install.phase === 'done' && (flow.stage === 'refused' || install.stranger)) return install.reread()
      return
    }
    flow.submit()
  }
  const run = running ? installActions(install) : null
  // A setup under way, or waiting on the person, outlives the dialog: closing it hides it, and the chip brings it back.
  const underWay = installs && install.phase !== 'idle' && flow.stage !== 'connecting' && flow.stage !== 'connected'
  const cancel = () => {
    if (install.setup !== null) install.dismiss()
    onClose()
  }
  const back = () => morph(() => setView(first ? 'intro' : 'form'))
  const title = text.title[view]
  const way = view === 'setup' ? route : flow.method
  const how = view === 'intro' ? text.alwaysOn : way === 'wsl' ? WSL : way === 'ssh' ? 'ssh' : 'https'
  // With WSL chosen and nothing under way: set the distro up, start it and set it up, or look for distros again.
  const wslAction = flow.method === 'wsl' ? flow.wsl.action : null
  const idle =
    flow.method === 'wsl'
      ? {
          label: wslAction === 'look' ? wslText.form.lookAgain : wslAction === 'start' ? wslText.form.startAndSetUp : wslText.form.setItUp,
          disabled: wslAction === null || (wslAction === 'look' && flow.wsl.looking),
          busy: wslAction === 'look' && flow.wsl.looking,
        }
      : { label: text.setItUp, disabled: flow.ssh.target.trim() === '', busy: false }
  return (
    <Dialog
      title={title}
      width={660}
      className={c.dialog}
      holding={flow.busy || install.busy}
      // Its steps, what it set up, or WSL's distros to pick from: more of the window, its buttons kept in sight.
      tall={view === 'form' && ((installs && sets && install.phase !== 'idle') || flow.method === 'wsl')}
      onClose={underWay ? onHide : onClose}
      onBack={view === 'setup' ? back : undefined}
      onSubmit={go}
      actions={
        running ? (
          <>
            {run?.secondary === 'stop' ? (
              <Button onClick={install.stop}>{text.stop}</Button>
            ) : (
              <Button onClick={cancel}>{text.cancel}</Button>
            )}
            {run?.other === 'upload' && (
              <Button variant={run.primary === null ? 'signal' : undefined} onClick={install.send}>
                {text.sendFromHere}
              </Button>
            )}
            {run?.other === 'pick' && (
              <Button variant={run.primary === null ? 'signal' : undefined} onClick={install.dismiss}>
                {wslText.form.another}
              </Button>
            )}
            {(run === null || run.primary !== null) && (
              <Button
                type="submit"
                variant="signal"
                busy={
                  run?.busy === true ||
                  (install.phase === 'done' && flow.stage === 'checking' && !install.stranger) ||
                  (run === null && install.phase === 'idle' && idle.busy)
                }
                disabled={run?.busy === true || (run === null && install.phase === 'idle' && idle.disabled)}
              >
                {run === null
                  ? install.phase !== 'done'
                    ? idle.label
                    : flow.stage === 'refused' || install.stranger
                      ? text.tryAgain
                      : text.readingIdentity
                  : run.primary}
              </Button>
            )}
          </>
        ) : view === 'form' ? (
          <>
            <Button onClick={cancel}>{text.cancel}</Button>
            {flow.action}
          </>
        ) : (
          <>
            <Button onClick={onClose}>{view === 'intro' ? text.notNow : text.cancel}</Button>
            <Button type="submit" variant="signal">
              {view === 'intro' ? text.setOneUp : route === 'pair' ? text.pasteCode : text.continue}
            </Button>
          </>
        )
      }
    >
      <Board flow={flow} view={view} stage={stage} how={how} route={route} />
      <div className={c.body}>
        {experimental}
        {view === 'intro' && (
          <div className={c.intro}>
            <h3 className={c.lede}>{text.lede(device.this)}</h3>
            <p className={c.copy}>{text.intro}</p>
          </div>
        )}
        {view === 'setup' && (
          <Routes
            route={route}
            installs={workspaces.setUp !== undefined}
            onRoute={(next) => {
              setRouted(true)
              morph(() => setRoute(next))
            }}
            wsl={onPc ? { line: wslLine(flow.wsl), easiest, detail: <WslDetail wsl={flow.wsl} /> } : undefined}
          />
        )}
        {view === 'form' && (
          <div className={c.form} key="form">
            {!installing && install.phase !== 'done' && (workspaces.pair !== undefined || onPc) && (
              <MethodSwitch
                flow={flow}
                pair={workspaces.pair !== undefined}
                wsl={onPc}
                onChange={(next) => {
                  setSwitched(true)
                  morph(() => flow.setMethod(next))
                }}
              />
            )}
            {flow.method === 'wsl' ? (
              !installing &&
              install.phase !== 'done' && (
                <>
                  <Distros wsl={flow.wsl} />
                  {install.refused !== null && <Refusal problem={install.refused} />}
                </>
              )
            ) : flow.method === 'ssh' ? (
              <HostField
                flow={flow}
                readOnly={install.phase !== 'idle' && install.phase !== 'failed'}
                focus={!first && !under && !switched}
                problem={install.refused}
                help={installs && install.phase === 'idle' ? text.installsThere : undefined}
              />
            ) : (
              <CodeField
                flow={flow}
                focus={!first && !switched}
                help={inOrder(
                  text.codeHelp<ReactNode>(
                    <Code key="pair">{PAIR_COMMAND}</Code>,
                    workspaces.setUp !== undefined && (
                      <button key="setup" type="button" className={c.link} onClick={() => morph(() => setView('setup'))}>
                        {text.notSetUp}
                      </button>
                    ),
                  ),
                )}
              />
            )}
            {installing && <InstallSteps install={install} />}
            {flow.method === 'ssh' && flow.found === null && flow.stage !== 'checking' && install.phase === 'idle' && (
              <Options flow={flow} />
            )}
            {flow.found !== null && !(installs && install.stranger) && (
              <>
                {installs && sets && install.phase === 'done' ? (
                  // Althar made this workspace itself, over a key the person trusted or in a distro on this PC: there's no identity to compare.
                  <InstallDone install={install} shortcut={BETWEEN} />
                ) : (
                  <p className={c.note}>
                    {flow.method === 'ssh'
                      ? inOrder(text.sameIdentity<ReactNode>(<Code key="status">{STATUS_COMMAND}</Code>))
                      : text.paired(relayed)}
                  </p>
                )}
                {/* A distro's workspace is named after it: Rename in Manage workspaces changes it. */}
                {flow.method !== 'wsl' && <NameField flow={flow} />}
              </>
            )}
            {flow.method === 'wsl' && flow.problem !== null && <Refusal problem={flow.problem} />}
            <LaterProblem flow={flow} />
          </div>
        )}
      </div>
    </Dialog>
  )
}
