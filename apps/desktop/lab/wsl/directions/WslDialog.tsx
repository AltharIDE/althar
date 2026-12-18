import { Icon } from '@althar/ui/foundations'
import { Button, CopyButton, LiveDot } from '@althar/ui/primitives'
import { SetupBoard, SetupSteps, type SetupStage } from '@althar/ui/setup'
import { Dialog } from '@althar/ui/primitives'

import { device } from '../../../src/renderer/shared/words/device'
import c from '../../../src/renderer/features/homes/Connect.module.css'
import { goHome } from './wslHomes'
import { DONE, distroLine, STEPS, useWsl, wsl, type Distro } from './wsl'
import s from './Wsl.module.css'

/*
 * Making a WSL distro a home, as Connect a home's walk draws it (SetupBoard, SetupSteps, the dialog's own route cards):
 * This PC and the distro inside it, joined by wsl.exe rather than ssh. Its distros to pick from, each with its WSL and
 * whether it runs; then Althar's steps in it, which need nothing of the person: no host, no key, no download, since
 * althar-host comes from this PC. Done, the window goes there, on its welcome.
 *
 * Picked from Connect a home (A), from the homes' menu (B, a press on the chip while it's set up), or from a folder in
 * WSL on New project (C).
 */

const COMMAND = {
  install: 'wsl --install',
  convert: (name: string) => `wsl --set-version ${name} 2`,
}

/** Ticks of the setup, with what each did, for the distro being set up. */
export const stepsOf = (distro: Distro | undefined, at: number) =>
  STEPS.map((label, index) => {
    const state = index < at ? ('done' as const) : index === at ? ('now' as const) : ('later' as const)
    const name = distro?.name ?? 'Ubuntu'
    const detail =
      state === 'done'
        ? [
            distro?.running === false ? 'Started' : 'Running already',
            `${distro?.release ?? 'Linux'} · x86_64 · 212 GB free · git 2.43`,
            'From this PC: 58 MB, checked',
            'Runs while Althar is open on this PC',
            'Claude Code and Codex, signed in',
          ][index]
        : state === 'now' && index === 2
          ? 'From this PC: 31 of 58 MB'
          : null
    return {
      label: label.replace('{distro}', name),
      state,
      detail,
      ...(state === 'now' && index === 2 ? { progress: { fraction: 0.54 } } : {}),
    }
  })

export function WslDialog({ title = 'A home in WSL', onBack }: { title?: string; onBack?: () => void }) {
  const { distros, picked, ubuntu, at } = useWsl()
  const distro = distros.find((one) => one.name === picked)
  const usable = distros.filter((one) => one.version === 2)
  const setting = ubuntu === 'setting'
  const done = ubuntu === 'home'
  const stage: SetupStage = done ? 'connected' : setting ? (at >= 3 ? 'connecting' : 'checking') : distro !== undefined ? 'draft' : 'empty'
  const close = () => wsl.set({ dialog: false })
  const go = () => {
    if (done) return goHome(true)
    if (distro === undefined || distro.version === 1 || setting) return
    wsl.setUp(distro.name)
  }
  return (
    <Dialog
      title={done ? `${picked} is a home` : setting ? `Setting up ${picked}` : title}
      width={660}
      className={c.dialog}
      tall={setting || done}
      onClose={close}
      onBack={setting || done ? undefined : onBack}
      onSubmit={go}
      actions={
        distros.length === 0 ? (
          <>
            <Button onClick={close}>Cancel</Button>
            <Button type="submit" variant="signal" icon="reload">
              Look again
            </Button>
          </>
        ) : done ? (
          <>
            <Button onClick={close}>Close</Button>
            <Button type="submit" variant="signal">
              Open {picked}
            </Button>
          </>
        ) : setting ? (
          <>
            <Button onClick={close}>Hide</Button>
            <Button type="submit" variant="signal" busy disabled>
              Setting it up…
            </Button>
          </>
        ) : (
          <>
            <Button onClick={close}>Cancel</Button>
            <Button type="submit" variant="signal" disabled={distro === undefined || distro.version === 1}>
              {distro !== undefined && distro.version === 2 && !distro.running ? 'Start it and set it up' : 'Set it up'}
            </Button>
          </>
        )
      }
    >
      <SetupBoard
        stage={distros.length === 0 ? 'empty' : stage}
        how="wsl"
        className={c.drawing}
        here={{ icon: 'computer', name: device.This, where: 'Windows 11' }}
        there={{
          icon: 'terminal',
          name: distro?.name ?? 'A WSL distro',
          unnamed: distro === undefined,
          where: distro === undefined ? 'Not on this PC yet' : (distro.release ?? 'WSL 2'),
          nowhere: distro === undefined,
          found: done || setting || distro !== undefined,
          aside: done && (
            <span className={c.live}>
              <LiveDot />
              Open
            </span>
          ),
        }}
      />
      <div className={c.body}>
        {distros.length === 0 ? (
          <div className={c.detail}>
            <p className={c.copy}>WSL is on this PC, with no Linux distro in it yet. Install one in a Windows terminal, then look again.</p>
            <div className={c.term}>
              <span className={c.prompt} aria-hidden="true">
                &gt;
              </span>
              <code className={c.command}>{COMMAND.install}</code>
              <CopyButton value={COMMAND.install} tone="onDark" className={c.termCopy} />
            </div>
          </div>
        ) : setting || done ? (
          <div className={c.form}>
            <SetupSteps label={`Setting up ${picked}`} steps={stepsOf(distro, done ? DONE : at)} />
            {done && (
              <p className={c.note}>
                Its projects open in a window of its own. Ctrl+Shift+H goes between {device.This} and {picked}.
              </p>
            )}
          </div>
        ) : (
          <div className={c.form}>
            <p className={c.copy}>
              Althar runs inside the distro, so tasks, git and terminals run in Linux, beside your code there. It installs itself; there’s
              nothing to set up by hand.
            </p>
            <div className={s.distros} role="radiogroup" aria-label="Distro">
              {distros.map((one) => (
                <button
                  key={one.name}
                  type="button"
                  role="radio"
                  aria-checked={one.name === picked}
                  className={c.route}
                  data-off={one.version === 1 || undefined}
                  onClick={() => wsl.set({ picked: one.name })}
                >
                  <span className={c.glyph}>
                    <Icon name="terminal" size={14} />
                  </span>
                  <span className={c.words}>
                    <span className={c.routeTitle}>
                      {one.name}
                      {one.default === true && <span className={c.tag}>Default</span>}
                    </span>
                    <span className={c.routeLine}>{distroLine(one)}</span>
                  </span>
                </button>
              ))}
            </div>
            {distro?.version === 1 && (
              <div className={c.detail}>
                <p className={c.aside}>{distro.name} runs WSL 1, which can’t keep a home. Change it to WSL 2 in a Windows terminal:</p>
                <div className={c.term}>
                  <span className={c.prompt} aria-hidden="true">
                    &gt;
                  </span>
                  <code className={c.command}>{COMMAND.convert(distro.name)}</code>
                  <CopyButton value={COMMAND.convert(distro.name)} tone="onDark" className={c.termCopy} />
                </div>
              </div>
            )}
            {usable.length > 0 && distro !== undefined && !distro.running && distro.version === 2 && (
              <p className={c.aside}>{distro.name} is stopped. Setting it up starts it.</p>
            )}
          </div>
        )}
      </div>
    </Dialog>
  )
}

/** The dialog wherever the lab has it open. */
export function WslDialogHere() {
  const { dialog } = useWsl()
  return dialog ? <WslDialog /> : null
}
