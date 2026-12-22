import type { App, Win } from './app'
import { appKind, expect, launch } from './driver'

/*
 * What the specs of a real agent share: which agent they are asked for, the app launched on a profile of its own with the
 * person's agents and their sign-in, and its model picked. They run by hand, against either app:
 *
 *   ALTHAR_REAL_AGENT=claude-code bunx playwright test e2e/real.spec.ts
 *   ALTHAR_E2E_APP=native ALTHAR_REAL_AGENT=claude-code bunx playwright test e2e/real.spec.ts
 */

const NAMES: Readonly<Record<string, string>> = { 'claude-code': 'Claude Code', codex: 'Codex' }

/** The agent asked for; none where the specs aren't. */
export const realAgent = process.env.ALTHAR_REAL_AGENT

/** As Althar calls it. */
export const agentName = (): string => NAMES[realAgent ?? ''] ?? realAgent ?? ''

/** Launches the app on `home`'s profile with the person's own agents, and `env` besides; or `build`, another build of it. */
export const launchReal = (home: string, env: Record<string, string> = {}, build?: string): Promise<App> =>
  launch(home, env, { own: true, ...(build === undefined ? {} : { build }) })

/** What names a picture or a file one of these writes, one app's beside the other's: Electron's as it always was. */
export const byApp = (name: string) => (appKind() === 'native' ? `${name}-native` : name)

/**
 * The agent's model in the picker whose button `picker` names: its first that `wanted` is in the name of, or its first.
 * Fails at once, saying so, where Althar has no model of the agent's to offer: it isn't on this computer, or signed in.
 */
export const pickModel = async (window: Win, picker: RegExp, wanted = process.env.ALTHAR_REAL_MODEL) => {
  const name = agentName()
  await window.getByRole('button', { name: picker }).click()
  await window.getByRole('button', { name: /All models/ }).click()
  const models = window.getByRole('dialog')
  const agent = models.getByRole('radio', { name: new RegExp(`^${name}`) })
  const use = models.getByRole('button', { name: /^Use / })
  await expect(models).toBeVisible()
  // Its agents are there with it; one with no models says why in their place.
  if ((await agent.count()) === 0) throw new Error(`Althar offers no ${name}: install it on this computer and sign in to it first`)
  await agent.click()
  const chosen = (wanted === undefined ? use : use.filter({ hasText: new RegExp(wanted, 'i') })).first()
  try {
    await expect(chosen).toBeVisible()
  } catch {
    const said = (await models.textContent())?.replace(/\s+/g, ' ').trim() ?? ''
    const which = wanted === undefined ? 'no model' : `no model named “${wanted}”`
    throw new Error(`Althar has ${which} of ${name}’s to use: is it signed in on this computer? The picker says: ${said}`)
  }
  await chosen.click()
}
