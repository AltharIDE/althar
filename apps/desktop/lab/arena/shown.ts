/** Which version of each canvas the app asked its host to show, as the canvas's place in the window reads it. */
const versions = new Map<string, number>()
const listeners = new Set<() => void>()
export const canvasShown = {
  get: (canvasId: string) => versions.get(canvasId) ?? null,
  set: (canvasId: string, version: number) => {
    if (versions.get(canvasId) === version) return
    versions.set(canvasId, version)
    for (const listener of listeners) listener()
  },
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => void listeners.delete(listener)
  },
}
