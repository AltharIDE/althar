import { join } from 'node:path'

import type { Loc, Win } from './app'
import { appKind, expect } from './driver'

/*
 * What the worker lab's spec (workerLab.spec.ts) does in either app: where the lab's release comes from, its shots, and
 * what stands on an agent's line of a worker's sheet, which has no name of its own: found as the person sees it.
 */

/** What an app is launched with to take the lab's release for Althar's, over the lab's ssh. */
export const labEnv = (lab: string, manifest: string): Record<string, string> => ({
  ALTHAR_SSH_TOOLS: join(lab, 'sshtools'),
  ALTHAR_HOST_RELEASE_KEY: join(lab, 'release.pub'),
  ALTHAR_HOST_RELEASE_MANIFEST: manifest,
  // The lab's certificate authority: Node's own way, and the system's, which the native app reads.
  NODE_EXTRA_CA_CERTS: join(lab, 'labca.pem'),
  ...(appKind() === 'native' ? { SSL_CERT_FILE: join(lab, 'labca.pem') } : {}),
})

/** A state kept as it is drawn, light and dark, whole or `what` alone, in a folder of the app's. */
export const shootLab = async (page: Win, name: string, what?: Loc) => {
  for (const scheme of ['light', 'dark'] as const) {
    await page.emulate({ colorScheme: scheme })
    await page.still()
    await (what ?? page).screenshot({ path: `test-results/worker-lab/${appKind()}/${name}-${scheme}.png`, animations: 'disabled' })
  }
  await page.emulate({ colorScheme: 'light' })
}

/** The one of `parts` on the line `name` stands on: an agent's button, or how it stands. */
export const onLineOf = async (name: Loc, parts: Loc, options: { readonly timeout?: number } = {}): Promise<Loc> => {
  let found: Loc | undefined
  await expect
    .poll(async () => {
      const line = await name.boundingBox()
      if (line === null) return false
      const middle = line.y + line.height / 2
      for (const part of await parts.all()) {
        const at = await part.boundingBox()
        if (at !== null && at.y <= middle && middle <= at.y + at.height) found = part
      }
      return found !== undefined
    }, options)
    .toBe(true)
  return found!
}
