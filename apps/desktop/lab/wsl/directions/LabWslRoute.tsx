import type { ReactNode } from 'react'

import { lab } from '../state'
import { useWsl, wsl } from './wsl'

/*
 * A: Connect a home, with WSL on this PC as one of its ways, first where the PC has a distro. Drawn by the seams in
 * Drawing.tsx and ConnectHome.tsx (vite.config.ts), and only in A, so today's app is untouched under 0.
 */

const pick = () => lab.get().pick

/** Connect a home's ways start on WSL where this PC has a distro (A): it's the one that needs nothing. */
export const labRoute = (): 'wsl' | 'ssh' => (pick() === 'a' && wsl.get().distros.length > 0 ? 'wsl' : 'ssh')

/** Three ways side by side where WSL is one of them. */
export const labRoutesStyle = () => (pick() === 'a' ? { gridTemplateColumns: 'repeat(3, minmax(0, 1fr))' } : undefined)

/** Over SSH stops being the easiest where WSL is offered beside it. */
export const labSshEasiest = () => pick() !== 'a'

/** WSL on this PC, as Connect a home's first way (A). */
export function LabWslRoute({
  route,
  onRoute,
  Card,
}: {
  route: string
  onRoute: (next: never) => void
  Card: (props: { on: boolean; onPick: () => void; icon: never; title: string; line: string; tag?: string }) => ReactNode
}) {
  const { distros } = useWsl()
  if (pick() !== 'a') return null
  const found = distros.filter((one) => one.version === 2)
  return (
    <Card
      on={route === 'wsl'}
      onPick={() => onRoute('wsl' as never)}
      icon={'terminal' as never}
      title="WSL"
      line={
        found.length === 0
          ? 'No distro in it yet.'
          : found.length === 1
            ? `${found[0]!.name}, on this PC.`
            : `${found.length} distros on this PC.`
      }
      tag="Easiest"
    />
  )
}

/** What choosing WSL means, under the ways. */
export function LabWslDetail({ className, copy }: { className: string; copy: string }) {
  const { distros } = useWsl()
  const found = distros.filter((one) => one.version === 2)
  return (
    <div className={className} key="wsl">
      <p className={copy}>
        {found.length === 0
          ? 'WSL is on this PC with no Linux distro in it yet. Install one, and Althar sets it up as a home.'
          : `Linux on this PC, through WSL. Althar installs itself in the distro, so tasks, git and terminals run in Linux, beside your code there. It runs while Althar is open: no server, no SSH key.`}
      </p>
    </div>
  )
}

/** The drawing's other card over WSL: the default distro, as WSL names it. */
export const labWslName = () => (wsl.get().distros.find((one) => one.default === true) ?? wsl.get().distros[0])?.name ?? 'A WSL distro'

/** Continue on WSL opens its own walk (WslDialog), in the dialog's place. */
export const labContinue = (route: string, close: () => void): boolean => {
  if (route !== 'wsl') return false
  close()
  wsl.set({ dialog: true })
  return true
}
