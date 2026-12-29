import { Spinner, CopyButton, LinkButton } from '@althar/ui/primitives'

import { device } from '../../shared/words/device'
import { RouteCard } from './Drawing'
import type { Wsl } from './useWsl'
import { wslText } from './useWsl'
import c from './Connect.module.css'
import s from './Workspaces.module.css'

/*
 * WSL in Connect a workspace: what choosing it means, beside the other ways; and, chosen, this PC's distros to pick the
 * one Althar sets up, each with its WSL and whether it runs, WSL's default picked to start with. A distro on WSL 1 says
 * how to move it to WSL 2, one that's a workspace already can't be picked, and where WSL has no distro, or isn't on this
 * PC, it says how to install one, for Look again.
 */

/* Commands for a Windows terminal, as they are typed: not words. */
const INSTALL = 'wsl --install'
/** A Windows terminal's prompt, before a command: a mark, not a word. */
const PROMPT = '>'
const toVersionTwo = (distro: string) => `wsl --set-version ${distro} 2`

/** A command to run in a Windows terminal, with Copy. */
export function Term({ command }: { command: string }) {
  return (
    <div className={c.term}>
      <span className={c.prompt} aria-hidden="true">
        {PROMPT}
      </span>
      <code className={c.command}>{command}</code>
      <CopyButton value={command} tone="onDark" className={c.termCopy} />
    </div>
  )
}

/** WSL's line on its way in: what it has on this PC that can be a workspace. */
export const wslLine = (wsl: Pick<Wsl, 'look' | 'usable'>) =>
  wsl.look === null
    ? wslText.route.looking
    : wslText.route.line(wsl.look.installed, wsl.usable.length, wsl.usable[0]?.name ?? '', device.this)

/** What choosing WSL means, under the ways to set a workspace up. */
export function WslDetail({ wsl }: { wsl: Wsl }) {
  if (wsl.look !== null && wsl.usable.length === 0 && wsl.distros.length === 0) return <Install wsl={wsl} />
  return (
    <div className={c.detail} key="wsl">
      <p className={c.copy}>{wslText.route.linux(device.this)}</p>
    </div>
  )
}

/** Where WSL has no distro, or isn't on this PC: how to install one, then Look again. */
function Install({ wsl }: { wsl: Wsl }) {
  return (
    <div className={c.detail} key="install">
      <p className={c.copy}>
        {wsl.look?.installed === false ? wslText.form.notInstalled(device.this) : wslText.form.noDistro(device.this)}
      </p>
      <Term command={INSTALL} />
    </div>
  )
}

/** The form with WSL chosen: this PC's distros, to pick the one Althar sets up. */
export function Distros({ wsl, disabled = false }: { wsl: Wsl; disabled?: boolean }) {
  if (wsl.look === null)
    return wsl.failed ? (
      <p className={c.aside}>{wslText.form.unread}</p>
    ) : (
      <output className={s.working}>
        <Spinner size="small" />
        {wslText.form.looking}
      </output>
    )
  if (wsl.failed)
    return (
      <p className={c.aside} role="alert">
        {wslText.form.unread}
      </p>
    )
  if (wsl.distros.length === 0) return <Install wsl={wsl} />
  const picked = wsl.picked
  return (
    <div className={c.detail}>
      <p className={c.copy}>{wslText.form.runsInside}</p>
      <div className={c.distros} role="radiogroup" aria-label={wslText.form.distros}>
        {wsl.distros.map((one) => {
          const saved = wsl.isSaved(one.name)
          return (
            <RouteCard
              key={one.name}
              on={picked?.name === one.name}
              onPick={() => wsl.pick(one.name)}
              icon="terminal"
              title={one.name}
              line={wslText.form.line(one.version, one.running, saved)}
              disabled={disabled || saved}
              faint={saved || one.version === 1}
              {...(one.default ? { tag: wslText.form.default, quietTag: true } : {})}
            />
          )
        })}
      </div>
      {picked?.version === 1 ? (
        <>
          <p className={c.aside}>{wslText.form.versionOne(picked.name)}</p>
          <Term command={toVersionTwo(picked.name)} />
        </>
      ) : picked !== null && !picked.running && !wsl.isSaved(picked.name) ? (
        <p className={c.aside}>{wslText.form.stopped(picked.name)}</p>
      ) : null}
      {!disabled && (
        <p className={c.aside}>
          <LinkButton onClick={wsl.lookAgain} disabled={wsl.looking}>
            {wslText.form.lookAgain}
          </LinkButton>
        </p>
      )}
    </div>
  )
}
