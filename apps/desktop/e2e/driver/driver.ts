import { expect as playwrightExpect } from '@playwright/test'

import type { App, Expected, LaunchOptions, Loc } from './app'
import { launchElectron } from './electron'
import { launchNative } from './native'
import { look } from './steps'

/*
 * What a spec on the driver imports: the app launched, Electron's unless `ALTHAR_E2E_APP=native` asks for the native
 * one, and `expect`, which checks a driver's locator as Playwright checks its own and passes anything else to
 * Playwright's (`expect.poll` too).
 */

export type { App, Loc, Win } from './app'

/** Which app the specs drive: `ALTHAR_E2E_APP`, `electron` unless it says `native`. */
export const appKind = (): App['kind'] => {
  const asked = process.env.ALTHAR_E2E_APP ?? 'electron'
  if (asked !== 'electron' && asked !== 'native') throw new Error(`ALTHAR_E2E_APP is electron or native, not ${asked}`)
  return asked
}

/**
 * Launches the app on `home`'s profile, with `home` as its home and the environment every spec's app has
 * (support.ts, `appEnv`), and `env` besides.
 */
export const launch = async (home: string, env: Record<string, string> = {}, options: LaunchOptions = {}): Promise<App> => {
  const app = await (appKind() === 'native' ? launchNative : launchElectron)(home, env, options)
  if (look.dark && options.scheme === undefined) await app.window.emulate({ colorScheme: 'dark' })
  if (look.size !== undefined) await app.window.setSize(...look.size)
  return app
}

const isLoc = (value: unknown): value is Loc => typeof value === 'object' && value !== null && 'expected' in value && 'getByRole' in value

function check(loc: Loc): Expected
function check<T>(value: T): ReturnType<typeof playwrightExpect<T>>
function check(value: unknown) {
  return isLoc(value) ? value.expected : playwrightExpect(value)
}

/** Playwright's `expect`, for a driver's locator as for its own. */
export const expect = Object.assign(check, {
  poll: playwrightExpect.poll,
  soft: playwrightExpect.soft,
  arrayContaining: (held: ReadonlyArray<unknown>): unknown => playwrightExpect.arrayContaining([...held]),
  any: (made: unknown): unknown => playwrightExpect.any(made),
  stringMatching: (said: string | RegExp): unknown => playwrightExpect.stringMatching(said),
})
