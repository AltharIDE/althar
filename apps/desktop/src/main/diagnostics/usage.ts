import { app, net, type WebContents } from 'electron'

import type { HeldPreferences } from '../preferences/heldPreferences'
import { hear } from '../ipc/ipc'
import { startedAtLogin } from './launch'
import { installOf, usageData, WELCOME_STEPS } from './usageData'

/*
 * Anonymous usage data from this launch (usageData.ts sends it, ADR-036),
 * once the preferences are read, so an event never goes before the person's
 * switch is known (and the install is read after them, so its first write
 * can't race a damaged file's), and once the app is ready, as its network
 * needs: from a release build, while the switch is on and DO_NOT_TRACK isn't
 * set. Its first events: Althar opened, and an update installed when it opens
 * on another version than last time. Then what the runtime says happened, a
 * window opened, once a day, and the welcome's own steps.
 */

export interface UsageOptions {
  /** PostHog's project key and host, as the build has them. */
  readonly target: { readonly key: string; readonly host: string }
  readonly profile: () => string
  readonly ready: Promise<void>
  readonly preferences: Pick<HeldPreferences, 'read' | 'usage' | 'usageSince'>
  /** Whether web contents are one of Althar's own windows on this computer's workspace: only they say the welcome's steps. */
  readonly mineLocal: (contents: WebContents) => boolean
}

export const startUsage = ({ target, profile, ready, preferences, mineLocal }: UsageOptions) => {
  const install = preferences.read.then(() => installOf(profile(), app.getVersion()))
  const usage = Promise.all([install, ready]).then(([install]) => {
    const sender = usageData({
      ...target,
      installId: install.id,
      app: { version: app.getVersion(), platform: process.platform, arch: process.arch },
      allowed: preferences.usage.allowed,
      generation: preferences.usage.generation,
      fetch: (url, options) => net.fetch(url, options),
    })
    sender.record({
      name: 'app_opened',
      properties: { launch: startedAtLogin() ? 'login' : 'foreground', install: install.first ? 'new' : 'returning' },
    })
    if (install.updatedFrom !== null) sender.record({ name: 'update_installed', properties: { from: install.updatedFrom } })
    return sender
  })
  /** Records what happened, at `at`, while the switch is on and was so when it happened. */
  const record = (said: unknown, at = Date.now()) => {
    if (!preferences.usage.allowed() || at <= preferences.usageSince()) return
    const generation = preferences.usage.generation()
    void usage.then((sender) => {
      if (preferences.usage.generation() === generation) sender.record(said, at)
    })
  }

  let lastWindowDay: number | undefined
  /** A window of Althar's shown or brought to the front: recorded once a day at most. */
  const windowOpened = () => {
    if (!preferences.usage.allowed()) return
    const at = Date.now()
    if (at <= preferences.usageSince()) return
    const day = Math.floor(at / 86_400_000)
    if (day === lastWindowDay) return
    lastWindowDay = day
    record({ name: 'app_window_opened' }, at)
  }

  const welcomeSeen = new Set<string>()
  hear('althar:welcome-usage', (event, action?: unknown, value?: unknown, outcome?: unknown) => {
    if (!mineLocal(event.sender) || event.senderFrame !== event.sender.mainFrame || !preferences.usage.allowed()) return
    if (
      action === 'project' &&
      (value === 'folder' || value === 'clone' || value === 'new') &&
      (outcome === 'created' || outcome === 'not_created')
    ) {
      record({ name: 'onboarding_project_attempt', properties: { source: value, outcome } })
    }
    if (action === 'step') {
      const step = WELCOME_STEPS.find((one) => one === value)
      if (step === undefined || welcomeSeen.has(step)) return
      welcomeSeen.add(step)
      record({ name: 'onboarding_step_seen', properties: { step } })
    }
    if (action === 'completed' && !welcomeSeen.has(action)) {
      welcomeSeen.add(action)
      record({ name: 'onboarding_completed' })
    }
  })

  return {
    /** This install's one id, read once the preferences are, whether or not the switch is on. */
    install,
    record,
    windowOpened,
    /** Lets what is on its way go. */
    stop: () => usage.then((sender) => sender.stop()),
  }
}
