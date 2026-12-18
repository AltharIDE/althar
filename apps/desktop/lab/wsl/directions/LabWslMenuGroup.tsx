import { Icon } from '@althar/ui/foundations'
import { MenuGroup, MenuItem, Spinner } from '@althar/ui/primitives'

import homes from '../../../src/renderer/features/homes/Homes.module.css'
import { homesUi } from '../../../src/renderer/features/homes/useHomes'
import { lab } from '../state'
import { goHome } from './wslHomes'
import { DONE, distroLine, STEPS, useWsl, wsl } from './wsl'
import s from './Wsl.module.css'

/*
 * B: the homes' menu lists this PC's WSL distros, each a press from being a home. Drawn by the seams in
 * HomeConnections.tsx (vite.config.ts), and only in B (the chip in C too).
 */

const pick = () => lab.get().pick

/** Under the homes in the menu: this PC's WSL distros that aren't homes yet, each set up in place as it's picked (B). */
export function LabWslMenuGroup() {
  const { distros, ubuntu, picked, at } = useWsl()
  if (pick() !== 'b') return null
  const shown = distros.filter((one) => !(one.name === 'Ubuntu' && ubuntu === 'home'))
  if (shown.length === 0) return null
  return (
    <MenuGroup label="WSL on this PC">
      {shown.map((one) => {
        const setting = ubuntu === 'setting' && picked === one.name
        return (
          <MenuItem
            key={one.name}
            lead={setting ? <Spinner size="small" /> : <Icon name="terminal" />}
            hint={
              <span className={s.menuHint}>
                {setting
                  ? `${Math.min(at + 1, DONE)} of ${DONE}`
                  : one.version === 1
                    ? 'WSL 1'
                    : one.running
                      ? 'Set up'
                      : 'Start and set up'}
              </span>
            }
            description={setting ? STEPS[Math.min(at, DONE - 1)]!.replace('{distro}', one.name) : distroLine(one)}
            disabled={one.version === 1 || ubuntu === 'setting'}
            onSelect={() => {
              homesUi.set({ menu: false })
              wsl.setUp(one.name, () => goHome(true))
            }}
          >
            {one.name}
          </MenuItem>
        )
      })}
    </MenuGroup>
  )
}

/** Beside the chip while a distro is set up from the menu: where it's got to, a press opening its steps (B, C). */
export function LabWslChip() {
  const { ubuntu, picked, at } = useWsl()
  if (ubuntu !== 'setting' || (pick() !== 'b' && pick() !== 'c')) return null
  return (
    <button
      type="button"
      className={homes.chip}
      title={`Setting up ${picked}`}
      aria-label={`${picked}: ${STEPS[at]?.replace('{distro}', picked) ?? ''}`}
      onClick={() => wsl.set({ dialog: true })}
    >
      <Spinner size="small" />
      <span className={homes.chipName}>{picked}</span>
      <span className={homes.chipQuiet}>{STEPS[Math.min(at, DONE - 1)]!.replace('{distro}', picked)}…</span>
    </button>
  )
}
