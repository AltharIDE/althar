import { device } from '../../../src/renderer/shared/words/device'
import { isWsl } from './wsl'

/*
 * Where a home is and its glyph, in the menus and Manage homes, once a WSL distro is one: in every direction where it
 * can be (vite.config.ts).
 */

/** Where a home is, under its name in the menus: a WSL distro says so rather than a target. */
export const labWhere = (home: { readonly ssh?: { readonly target: string }; readonly https?: { readonly origin: string } }) =>
  isWsl(home) ? `WSL on ${device.this}` : (home.ssh?.target ?? home.https?.origin ?? '')

/** The same, drawn: a server's target in mono, as code; a WSL distro's in words. */
export const labWhereNode = (home: Parameters<typeof labWhere>[0], mono: string) =>
  isWsl(home) ? <span>{labWhere(home)}</span> : <span className={mono}>{labWhere(home)}</span>

/** Where a home is, in Manage homes: a WSL distro's place is words, not an address, so not in mono. */
export const labWhereFace = (home: Parameters<typeof labWhere>[0]) => (isWsl(home) ? { font: '400 12.5px/15px var(--font)' } : undefined)

/** A home's glyph: a WSL distro's is a terminal, a server's a home. */
export const labGlyph = (home: { readonly ssh?: { readonly target: string } } | null | undefined, otherwise: string) =>
  isWsl(home) ? 'terminal' : otherwise
