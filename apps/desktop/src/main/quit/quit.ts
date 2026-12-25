import { words } from '@althar/words'
import { app, Notification } from 'electron'

import type { EdgeState } from '../edge/edgeWindows'
import { claimOnce } from '../preferences/claimOnce'
import type { HeldPreferences } from '../preferences/heldPreferences'
import { hearOnce, stopHearing, tell } from '../ipc/ipc'
import type { Logs } from '../diagnostics/logs'
import { writeAppPreference } from '../preferences/preferences'
import { idle, isQuitAnswer, lastClosedDoes, type QuitAnswer, type QuitQuestion, type Work, workIn } from './quitWork'
import type { RuntimeProcess } from '../runtimeProcess/runtimeProcess'
import type { Windows } from '../windows/windows'

/*
 * Quitting with work under way says what it will stop and asks (DEV-118): the
 * runtime counts the leads and reviews in a turn, the runs going, what
 * agents left running and the terminals running something, and the window asks the person to quit, to keep it all
 * working in the background (where the edge keeps Althar in reach), or to
 * carry on. A Quit asked again while the question is open is their yes. With
 * nothing at work it quits as it always did. Keeping it working in the
 * background is remembered: closing the last window then doesn't quit,
 * even after reopening it.
 *
 * Off a Mac, where Althar is in the system tray, closing its last window
 * leaves it there, with its work, as on a Mac (DEV-122): the first time, a
 * notification says where it went, once for the profile. Where the desktop
 * shows no tray, closing the last window quits, through the same question.
 */

/** What Althar says the first time closing its last window leaves it in the system tray. */
export const inTrayText = {
  get title() {
    return words.main.app.quit.inTray.title
  },
  get body() {
    return words.main.app.quit.inTray.body
  },
}

const NOT_COUNTED: Work = { leads: 0, reviews: 0, runs: 0, left: 0, terminals: 0 }
const QUIT_ASK_WAIT = 4_000
/** How soon a runtime that can't tell yet is asked again. */
const ASK_AGAIN = 100
/** A spec of Quit's own makes the runtime give no answer (ALTHAR_QUIT_UNANSWERED=1), which waiting out the time would only make slow. */
const quitUnanswered = __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_QUIT_UNANSWERED === '1'
/*
 * The end-to-end tests close the app with work still running, which Quit would ask about and wait on: they quit without
 * asking, unless a spec of Quit's own says otherwise (ALTHAR_QUIT_WITHOUT_ASKING=0).
 */
const quitWithoutAsking = __ALTHAR_TEST_HOOKS__ && process.env.ALTHAR_QUIT_WITHOUT_ASKING === '1'

export interface QuitOptions {
  readonly runtime: Pick<RuntimeProcess, 'current' | 'ask' | 'unopened'>
  readonly windows: Pick<Windows, 'all' | 'count' | 'bringForward'>
  /** Where the edge shows, once it is drawn: working in the background keeps Althar in reach there. */
  readonly edge: () => Promise<EdgeState> | undefined
  /** The version of the update that waits to install, which quitting installs; null for none. */
  readonly update: () => string | null
  readonly preferences: Pick<HeldPreferences, 'hold' | 'now' | 'read'>
  readonly profile: () => string
  readonly logs: Pick<Logs, 'error'>
  /** Althar is quitting: its windows closing is not the person closing them. */
  readonly quitting: () => boolean
}

export const askingToQuit = ({ runtime, windows, edge, update, preferences, profile, logs, quitting }: QuitOptions) => {
  /* The person has said Quit, or nothing is at work: the runtime may be asked to stop. */
  let quitConfirmed = false
  /* Quit asked what it stops and is waiting on the person: another Quit meanwhile is their yes. */
  let quitAsking: { readonly settle: (answer: QuitAnswer) => void } | undefined
  /* The person chose to keep working in the background: closing the last window doesn't quit, even after reopening it. */
  let keepingOn = false

  /** The runtime's count, or nothing for it, if it doesn't give one in time. One that says at once that it can't tell yet is asked again until then. */
  const askRuntimeWork = async (): Promise<Work | null> => {
    const until = Date.now() + QUIT_ASK_WAIT
    for (;;) {
      const left = Math.max(0, until - Date.now())
      const said = await Promise.race([runtime.ask('work', null), new Promise<null>((resolve) => setTimeout(() => resolve(null), left))])
      const work = workIn(said)
      if (work !== null || runtime.current() === undefined || runtime.unopened() || Date.now() >= until) return work
      await new Promise((resolve) => setTimeout(resolve, ASK_AGAIN))
    }
  }

  /**
   * What is at work. A system that ends the session ends the runtime and Althar in one, with nobody there for a question: a
   * runtime that went as it was asked never answers, and the one after it is asked instead.
   */
  const workNow = async (): Promise<Work | null> => {
    if (quitUnanswered) return null
    const asked = runtime.current()
    const work = await askRuntimeWork()
    return work === null && runtime.current() !== asked ? askRuntimeWork() : work
  }

  /**
   * The last window closing quits off a Mac, and so does the last of the app's
   * windows when no edge page is left: two requests for one quit, which is not
   * the person saying yes to the question the first one asks.
   */
  const quitWhenNoneLeft = () => {
    if (quitAsking === undefined) app.quit()
  }

  /** Whether the system shows a tray with Althar's mark in it; no until the edge is drawn, or where it can't be told. */
  const inTray = async () => {
    const place = await Promise.resolve(edge()).catch(() => undefined)
    return place?.tray === true
  }

  /* Closing the last window left Althar in the tray: said once for the profile, claimed so it is never said twice (claimOnce.ts). */
  const claimInTray = claimOnce(
    async () => {
      await preferences.read
      return preferences.now().inTraySaid
    },
    async () => {
      preferences.hold({ inTraySaid: true })
      await writeAppPreference(profile(), 'inTraySaid', true)
    },
  )
  /* Kept until it is clicked or closed, so it isn't collected before then. */
  let inTraySaid: Notification | undefined
  /** Says, the first time, that Althar is in the tray; pressed, it opens the window. Quietly: nothing needs the person. */
  const sayInTray = async () => {
    if (!Notification.isSupported() || !(await claimInTray())) return
    const notification = new Notification({ ...inTrayText, silent: true })
    const done = () => {
      if (inTraySaid === notification) inTraySaid = undefined
    }
    notification.on('click', () => {
      done()
      windows.bringForward()
    })
    notification.on('close', done)
    inTraySaid = notification
    notification.show()
  }

  /** Asks in the window, and waits for the answer: the window closing is a Cancel. */
  const askInWindow = (question: QuitQuestion, settle: Promise<QuitAnswer>) => {
    const { window, fresh } = windows.bringForward()
    const send = () => tell(window.webContents, 'althar:quit-ask', question)
    if (fresh || window.webContents.isLoading()) window.webContents.once('did-finish-load', send)
    else send()
    return new Promise<QuitAnswer>((resolve) => {
      const gone = () => resolve('cancel')
      window.once('closed', gone)
      hearOnce('althar:quit-answer', (_event, answer: unknown) => resolve(isQuitAnswer(answer) ? answer : 'cancel'))
      void settle.then((answer) => {
        window.removeListener('closed', gone)
        resolve(answer)
      })
    }).finally(() => {
      stopHearing('althar:quit-answer')
      if (!window.isDestroyed()) tell(window.webContents, 'althar:quit-ask', null)
    })
  }

  const askToQuit = async () => {
    if (quitAsking !== undefined) return quitAsking.settle('quit')
    let settle: (answer: QuitAnswer) => void = () => undefined
    let early: QuitAnswer | undefined
    const asked = new Promise<QuitAnswer>((resolve) => {
      settle = (answer) => {
        early ??= answer
        resolve(answer)
      }
    })
    quitAsking = { settle }
    try {
      const work = await workNow()
      // A runtime that is gone, or couldn't open the store, has nothing at work, and the page that says so has no place for a
      // question; one that doesn't answer may have, so the question is asked without counts.
      const unknown = work === null && runtime.current() !== undefined && !runtime.unopened()
      let answer: QuitAnswer
      // Whether the edge keeps Althar in reach with its windows closed: round the notch, where there is one, or in a tray.
      let background = false
      if (early !== undefined) answer = early
      else if (!unknown && (work === null || idle(work))) answer = 'quit'
      else {
        const place = await edge()
        background = place !== undefined && ((place.place === 'island' && place.notch) || place.tray)
        answer = await askInWindow({ work: work ?? NOT_COUNTED, background, update: update() }, asked)
      }
      if (answer === 'quit') {
        preferences.hold({ keepWorkingOnClose: false })
        await writeAppPreference(profile(), 'keepWorkingOnClose', false).catch((error: unknown) =>
          logs.error('Could not remember the close choice', { error: String(error) }),
        )
        quitConfirmed = true
        app.quit()
      } else if (answer === 'background') {
        keepingOn = true
        preferences.hold({ keepWorkingOnClose: true })
        for (const window of windows.all()) window.close()
        await writeAppPreference(profile(), 'keepWorkingOnClose', true).catch((error: unknown) =>
          logs.error('Could not remember the close choice', { error: String(error) }),
        )
      } else if (windows.count() === 0 && process.platform !== 'darwin' && !background) {
        // The window that asked was closed, which is a Cancel; with no tray either, Althar would be left with nothing to see.
        windows.bringForward()
      }
    } finally {
      quitAsking = undefined
    }
  }

  return {
    /** Whether the runtime may be asked to stop as Althar quits: the person said so, or nothing was at work. */
    confirmed: () => quitConfirmed || quitWithoutAsking,
    /** Asks the person what to do with the work under way, and does it; a Quit again while it asks is their yes. */
    ask: askToQuit,
    /** Whether closing the last window keeps Althar working, as the person chose. */
    keepOn: (on: boolean) => {
      keepingOn = on
    },
    /**
     * Off a Mac, closing Althar's last window leaves it in the system tray, saying so the first time, where the system shows
     * one; elsewhere it quits, unless the person chose to keep working in the background (`lastClosedDoes`).
     */
    lastClosed: () => {
      if (process.platform === 'darwin' || quitting()) return
      void inTray().then((tray) => {
        // A window opened meanwhile, or Althar began quitting: closing it has nothing more to do.
        if (quitting() || windows.count() > 0) return
        const does = lastClosedDoes(process.platform, tray, keepingOn)
        if (does === 'tray') void sayInTray()
        else if (does === 'quit') quitWhenNoneLeft()
      })
    },
  }
}
