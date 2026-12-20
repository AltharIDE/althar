import { type ReactNode } from 'react'
import { PAIRING_CODE_MAX_LENGTH } from '@althar/contracts'
import { inOrder } from '@althar/ui/lib'
import { Icon, type IconName, ProjectInk, ProjectMark } from '@althar/ui/foundations'
import { Caret, Code, CopyButton, Disclosure, DisclosureTrigger, Fold, LiveDot, Problem } from '@althar/ui/primitives'
import { SetupBoard, SetupField, SetupMethod, type SetupStage } from '@althar/ui/setup'
import { words } from '@althar/words'

import { device } from '../../shared/words/device'
import { OptionFields } from './ConnectWorkspace'
import { BY_HAND } from './SetUp'
import type { Flow } from './useFlow'
import { wslText } from './useWsl'
import s from './Connect.module.css'

/*
 * Connect a workspace's drawing, on the kit's setup walk (SetupBoard, which Add a worker draws too): this computer and the
 * workspace being made, joined by a line drawn as the connection stands (drafted, being reached, found, connecting,
 * connected, or broken where it failed), the home's card filling in as it's typed and found; the ways a computer
 * becomes a workspace (on a PC, a distro in WSL first, where it has one); and the fields it asks for.
 */

const text = words.app.connections.drawing

/* Programs and commands, as they are typed: not words. */
const SSH = 'ssh'
const PROGRAM = 'althar-host'
export const PAIR_COMMAND = 'althar-host pair'
/** Over the line between this PC and a distro: the program that joins them. */
export const WSL = 'wsl'

export type View = 'intro' | 'setup' | 'form'
export type Route = 'ssh' | 'pair' | 'wsl'

const SAMPLE = [
  { id: 'prj_kestrel', ink: ProjectInk.Clay },
  { id: 'prj_ledger', ink: ProjectInk.Moss },
  { id: 'prj_atlas', ink: ProjectInk.Indigo },
]

export function Board({ flow, view, stage, how, route }: { flow: Flow; view: View; stage: SetupStage; how: string; route?: Route }) {
  if (view === 'form' ? flow.method === 'wsl' : view === 'setup' && route === 'wsl')
    return <WslBoard flow={flow} view={view} stage={stage} />
  const intro = view === 'intro'
  const found = flow.found !== null && view === 'form'
  const name = view === 'form' ? flow.name.trim() : text.yourServer
  const where = view === 'setup' ? text.notSetUpYet : view === 'form' ? flow.where : ''
  return (
    <SetupBoard
      stage={stage}
      how={how}
      className={s.drawing}
      here={{ icon: 'computer', name: device.This, where: text.canSleep }}
      there={{
        icon: 'home',
        name: name === '' ? text.newWorkspace : name,
        unnamed: name === '',
        ...(intro
          ? {}
          : {
              where: where === '' ? (flow.method === 'ssh' ? text.userAtHost : text.fromCode) : where,
              nowhere: where === '' || view === 'setup',
            }),
        found: found || intro,
        aside: flow.stage === 'connected' && view === 'form' && (
          <span className={s.live}>
            <LiveDot />
            {text.open}
          </span>
        ),
        under: intro && (
          <span className={s.shelf}>
            {SAMPLE.map((one) => (
              <ProjectMark key={one.id} seed={one.id} ink={one.ink} size={26} running />
            ))}
          </span>
        ),
        revealed: found,
        reveal: flow.found !== null && (
          <div className={s.identity}>
            <Chunked workspaceId={flow.found.workspaceId} className={s.workspaceId} />
            <CopyButton value={flow.found.workspaceId} ghost className={s.copyId} />
          </div>
        ),
      }}
    />
  )
}

/**
 * The drawing with a distro in WSL: this PC, and the distro inside it, joined by wsl.exe rather than ssh. The distro's card
 * is the one picked, with its WSL and whether it runs; found, its identity unfolds under it, as a server's does.
 */
function WslBoard({ flow, view, stage }: { flow: Flow; view: View; stage: SetupStage }) {
  const { wsl } = flow
  const picked = wsl.picked
  const name = view === 'form' ? wsl.name : (picked?.name ?? '')
  const found = flow.found !== null && view === 'form'
  return (
    <SetupBoard
      stage={stage}
      how={WSL}
      className={s.drawing}
      here={{ icon: 'computer', name: device.This, where: wslText.windows }}
      there={{
        icon: 'terminal',
        name: name === '' ? wslText.aDistro : name,
        unnamed: name === '',
        where: picked === null ? wslText.notHereYet(device.this) : wslText.form.line(picked.version, picked.running, false),
        nowhere: picked === null,
        found: picked !== null,
        aside: flow.stage === 'connected' && view === 'form' && (
          <span className={s.live}>
            <LiveDot />
            {text.open}
          </span>
        ),
        revealed: found,
        reveal: flow.found !== null && (
          <div className={s.identity}>
            <Chunked workspaceId={flow.found.workspaceId} className={s.workspaceId} />
            <CopyButton value={flow.found.workspaceId} ghost className={s.copyId} />
          </div>
        ),
      }}
    />
  )
}

/**
 * The ways a computer becomes a workspace: Althar sets a server up over SSH, or it's set up there and pairs with a code;
 * and on a PC, a distro in WSL, first where the PC has one that can be, as the way that needs nothing.
 */
export function Routes({
  route,
  onRoute,
  installs = true,
  wsl,
}: {
  route: Route
  onRoute: (next: Route) => void
  /** Althar can install it over SSH here; where it can't (the Flatpak), the server is set up by hand and reached over SSH. */
  installs?: boolean
  /** WSL on this PC, where it's Windows: its line, whether it's the easiest way (a distro that can be a workspace), and what choosing it means. */
  wsl?: { readonly line: string; readonly easiest: boolean; readonly detail: ReactNode } | undefined
}) {
  const easiest = wsl?.easiest === true
  return (
    <div className={s.setup}>
      <div className={s.routes} data-ways={wsl === undefined ? undefined : 3} role="radiogroup" aria-label={text.howToSetUp}>
        {wsl !== undefined && easiest && (
          <RouteCard
            on={route === 'wsl'}
            onPick={() => onRoute('wsl')}
            icon="terminal"
            title={wslText.route.title}
            line={wsl.line}
            tag={text.easiest}
          />
        )}
        <RouteCard
          on={route === 'ssh'}
          onPick={() => onRoute('ssh')}
          icon="terminal"
          title={text.overSsh}
          line={installs ? text.installsForYou : text.setUpThere}
          {...(installs && !easiest ? { tag: text.easiest } : {})}
        />
        <RouteCard on={route === 'pair'} onPick={() => onRoute('pair')} icon="globe" title={text.withCode} line={text.printsOne} />
        {wsl !== undefined && !easiest && (
          <RouteCard on={route === 'wsl'} onPick={() => onRoute('wsl')} icon="terminal" title={wslText.route.title} line={wsl.line} />
        )}
      </div>
      {route === 'wsl' && wsl !== undefined ? (
        wsl.detail
      ) : route === 'ssh' && installs ? (
        <div className={s.detail} key="ssh">
          <p className={s.copy}>
            {inOrder(text.anyServerInstalls<ReactNode>(<Code key="ssh">{SSH}</Code>, device.this, <Code key="host">{PROGRAM}</Code>))}
          </p>
        </div>
      ) : route === 'ssh' ? (
        <div className={s.detail} key="ssh">
          <p className={s.copy}>{inOrder(text.anyServerByHand<ReactNode>(<Code key="ssh">{SSH}</Code>, device.this))}</p>
          <p className={s.aside}>
            {text.notRunning}{' '}
            <a className={s.link} href={BY_HAND} target="_blank" rel="noreferrer">
              {text.byHand}
              <Icon name="external" size={10} />
            </a>
          </p>
        </div>
      ) : (
        <div className={s.detail} key="pair">
          <div className={s.term}>
            <span className={s.prompt} aria-hidden="true">
              $
            </span>
            <code className={s.command}>{PAIR_COMMAND}</code>
            <CopyButton value={PAIR_COMMAND} tone="onDark" className={s.termCopy} />
          </div>
          <p className={s.copy}>{text.overHttps}</p>
          <p className={s.aside}>
            {text.notRunning}{' '}
            <a className={s.link} href={BY_HAND} target="_blank" rel="noreferrer">
              {text.byHand}
              <Icon name="external" size={10} />
            </a>
          </p>
        </div>
      )}
    </div>
  )
}

/** A way to choose, as a card: a way to set a workspace up, or a distro to set up. */
export function RouteCard({
  on,
  onPick,
  icon,
  title,
  line,
  tag,
  quietTag = false,
  disabled = false,
  faint = false,
}: {
  on: boolean
  onPick: () => void
  icon: IconName
  title: string
  line: string
  tag?: string
  /** The tag says a fact (WSL's default), not a recommendation: in ink, not the live colour. */
  quietTag?: boolean
  disabled?: boolean
  /** It can't be the one: a distro on WSL 1, or a workspace already. */
  faint?: boolean
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={on}
      className={s.route}
      onClick={onPick}
      disabled={disabled}
      data-faint={faint || undefined}
    >
      <span className={s.glyph}>
        <Icon name={icon} size={14} />
      </span>
      <span className={s.words}>
        <span className={s.routeTitle}>
          {title}
          {tag !== undefined && (
            <span className={s.tag} data-quiet={quietTag || undefined}>
              {tag}
            </span>
          )}
        </span>
        <span className={s.routeLine}>{line}</span>
      </span>
    </button>
  )
}

export function MethodSwitch({
  flow,
  onChange,
  pair = true,
  wsl = false,
}: {
  flow: Flow
  onChange: (next: Flow['method']) => void
  /** A pairing code is one of them: not where Althar can't pair (a build without it). */
  pair?: boolean
  /** WSL is one of them, first: on a PC. */
  wsl?: boolean
}) {
  return (
    <SetupMethod
      label={text.method}
      value={flow.method}
      onChange={onChange}
      options={[
        ...(wsl ? [{ value: 'wsl' as const, label: wslText.method, disabled: flow.busy }] : []),
        ...(pair ? [{ value: 'pair' as const, label: text.pairingCode, disabled: flow.busy }] : []),
        { value: 'ssh' as const, label: text.ssh, disabled: flow.busy },
      ]}
    />
  )
}

export function HostField({
  flow,
  focus,
  help,
  problem,
  readOnly = false,
}: {
  flow: Flow
  focus: boolean
  help?: ReactNode
  /** Where the form's own check has none: a setup that couldn't start. */
  problem?: string | null
  readOnly?: boolean
}) {
  return (
    <SetupField
      label={text.sshHost}
      help={help}
      problem={flow.problem ?? problem ?? null}
      mono
      value={flow.ssh.target}
      readOnly={readOnly || flow.stage === 'connecting'}
      placeholder={text.hostPlaceholder}
      spellCheck={false}
      autoComplete="off"
      maxLength={4096}
      // oxlint-disable-next-line jsx-a11y/no-autofocus -- the dialog is opened to type a host; its first field takes the keys.
      autoFocus={focus}
      onChange={(event) => flow.ssh.setTarget(event.currentTarget.value)}
    />
  )
}

export function Options({ flow }: { flow: Flow }) {
  return (
    <Disclosure>
      <DisclosureTrigger>
        <button type="button" className={s.more}>
          {text.options} <Caret />
        </button>
      </DisclosureTrigger>
      <Fold bleed={false}>
        <OptionFields form={flow.ssh} />
      </Fold>
    </Disclosure>
  )
}

export function CodeField({ flow, focus, help }: { flow: Flow; focus: boolean; help: ReactNode }) {
  return (
    <SetupField
      label={text.pairingCode}
      help={help}
      problem={flow.method === 'pair' && flow.pair.info === null ? flow.pair.problem : null}
      type="password"
      value={flow.pair.code}
      maxLength={PAIRING_CODE_MAX_LENGTH}
      disabled={flow.pair.pending}
      autoComplete="off"
      spellCheck={false}
      // oxlint-disable-next-line jsx-a11y/no-autofocus -- the dialog is opened to paste a code; its first field takes the keys.
      autoFocus={focus}
      onChange={(event) => flow.pair.setCode(event.currentTarget.value)}
    />
  )
}

export function NameField({ flow }: { flow: Flow }) {
  return (
    <SetupField
      label={text.name}
      value={flow.name}
      maxLength={120}
      disabled={flow.stage === 'connecting' || flow.stage === 'connected'}
      autoComplete="off"
      placeholder={text.namePlaceholder}
      onChange={(event) => flow.setName(event.currentTarget.value)}
    />
  )
}

/** A problem with what was found or connecting to it, where no field has it. */
export function LaterProblem({ flow }: { flow: Flow }) {
  if (flow.method === 'pair' && flow.pair.info !== null && flow.pair.problem !== null)
    return <Problem size="small">{flow.pair.problem}</Problem>
  return null
}

/** An identity in groups of four, for comparing by eye with what the host prints. */
export function Chunked({ workspaceId, className }: { workspaceId: string; className?: string }) {
  const [kind, rest = ''] = workspaceId.split('_')
  const groups = rest.match(/.{1,4}/g) ?? []
  return (
    <code className={className} aria-label={workspaceId} title={workspaceId}>
      <span aria-hidden="true">
        <span className={s.kind}>{kind}_</span>
        {groups.map((group, at) => (
          <span key={at} className={s.group}>
            {group}
          </span>
        ))}
      </span>
    </code>
  )
}
