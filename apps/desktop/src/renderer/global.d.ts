import type { Host } from './data/Services'

declare global {
  interface Window {
    /** What the preload exposes. */
    readonly althar: Host
  }
}
