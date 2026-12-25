import { homedir, hostname, userInfo } from 'node:os'

import { app, net, type WebContents } from 'electron'

import { masker } from '../../logs/mask'
import { childKind, type CrashReports, crashReports, goneBadly, type HiddenNames, namesLearned, newDumps } from './crashReports'
import type { HeldPreferences } from '../preferences/heldPreferences'
import { hear } from '../ipc/ipc'
import { factsIn, type RuntimeFacts } from '../report/facts'
import { storeFacts } from '../report/mainFacts'

/*
 * Crash reports from this launch (crashReports.ts makes and sends them,
 * ADR-046), as usage data: once the preferences and the install are read and
 * the app is ready, from a release build, while their own switch is on and
 * DO_NOT_TRACK isn't set. What fails before then waits for it. Their first:
 * a native crash since the last launch, once each. Then what main, the
 * window and the runtime couldn't handle, and a process that stopped, each
 * masked as Report a problem masks.
 */

export interface CrashesOptions {
  /** PostHog's project key and host, as the build has them. */
  readonly target: { readonly key: string; readonly host: string }
  readonly profile: () => string
  /** This install's one id, usage data's own. */
  readonly install: Promise<{ readonly id: string }>
  readonly ready: Promise<void>
  readonly preferences: Pick<HeldPreferences, 'crashes'>
  /**
   * The runtime's answer, asked for the projects' and repositories' names, while it runs and holds the store; undefined
   * where none runs, and main reads the store itself.
   */
  readonly askNames: () => Promise<unknown> | undefined
  /** Whether web contents are a page beside a conversation: the web's, not Althar's. */
  readonly isPage: (contents: WebContents) => boolean
  readonly quitting: () => boolean
}

export const startCrashReports = ({ target, profile, install, ready, preferences, askNames, isPage, quitting }: CrashesOptions) => {
  /* The projects' and repositories' names to hide, all those learned this launch: the runtime holds the store while it runs, so it is asked; without one, main reads it. */
  let namesKnown: HiddenNames = { projects: [], repositories: [] }
  const namesNow = async () => {
    let read: Pick<RuntimeFacts, 'projects' | 'repositories'> | null = null
    try {
      const asked = askNames()
      read =
        asked === undefined
          ? storeFacts(profile())
          : factsIn(await Promise.race([asked, new Promise((resolve) => setTimeout(() => resolve(null), 2_000))]))
    } catch {
      read = null
    }
    // Added to what was learned, never in its place: a name renamed or removed is hidden still. A store that couldn't be read, or a runtime that couldn't say, adds none.
    namesKnown = namesLearned(namesKnown, read)
    return namesKnown
  }

  /** What hides the person in a crash report, as Report a problem does: their home, who they are, this computer, and every project's and repository's name learned this launch. */
  const maskHere = async () => {
    const known = await namesNow()
    let user: string | undefined
    try {
      user = userInfo().username
    } catch {
      user = undefined
    }
    return masker({
      // The end-to-end tests give a workspace of their own, as the repositories found do; packaged builds leave this out.
      home: (__ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_CODE_HOME) || homedir(),
      ...(user === undefined ? {} : { user }),
      device: hostname(),
      names: { project: known.projects, repository: known.repositories },
    })
  }

  const crashes = Promise.all([install, ready]).then(([install]) => {
    const sender = crashReports({
      ...target,
      installId: install.id,
      app: { version: app.getVersion(), platform: process.platform, arch: process.arch },
      allowed: preferences.crashes.allowed,
      generation: preferences.crashes.generation,
      fetch: (url, options) => net.fetch(url, options),
      mask: maskHere,
    })
    void newDumps(app.getPath('crashDumps'), profile())
      .then((dumps) => {
        for (const dump of dumps) sender.native(dump)
      })
      .catch(() => undefined)
    return sender
  })
  /** Reports a crash once the sender is there; reporting never fails into what failed. */
  const report = (made: (sender: CrashReports) => void) => {
    if (!preferences.crashes.allowed()) return
    const accepted = preferences.crashes.generation()
    void crashes
      .then((sender) => {
        if (preferences.crashes.allowed() && preferences.crashes.generation() === accepted) made(sender)
      })
      .catch(() => undefined)
  }

  // Watched, not handled, as the log does (logs.ts): what Electron does with them stays as it was.
  process.on('uncaughtExceptionMonitor', (thrown) => report((sender) => sender.thrown(thrown, 'main', 'uncaught')))
  process.on('unhandledRejection', (reason) => report((sender) => sender.thrown(reason, 'main', 'rejection')))
  // The window's own, as it sends them for the log (renderer/shared/window/windowErrors.ts).
  hear('althar:window-error', (_event, error: unknown) => report((sender) => sender.fromWindow(error)))
  // A window's page, or a process of Althar's, that crashed or failed; nothing Althar stopped itself, nor anything as it quits.
  app.on('render-process-gone', (_event, contents, details) => {
    // A page beside a conversation is the web's, not Althar's: its line under its bar says it stopped.
    if (isPage(contents)) return
    if (goneBadly(details.reason) && !quitting()) report((sender) => sender.gone('window', details))
  })
  app.on('child-process-gone', (_event, details) => {
    if (goneBadly(details.reason) && !quitting()) report((sender) => sender.gone(childKind(details), details))
  })

  return {
    report,
    /** Lets what is on its way go. */
    stop: () => crashes.then((sender) => sender.stop()),
  }
}
