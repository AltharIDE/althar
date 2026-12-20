/*
 * Keeps this computer awake while work runs (Linear DEV-14). A sleeping
 * computer stops every agent, which looks like a hung run, so while any task
 * runs or waits Althar holds the system from sleeping: the Mac's
 * app-suspension assertion, or in a Flatpak the desktop's Inhibit portal
 * (inhibit.ts). The display may still sleep. Only while the person wants it,
 * and only on battery if they said so too. Released as soon as nothing runs.
 * Where the system says it can't hold, that is said beside the setting, until
 * a hold later takes.
 */

export interface Power {
  /**
   * Starts holding this computer awake; what lets it go. Where the system can say whether it holds, `said` hears it,
   * never before this returns and never once it is let go: true as it holds, false where it can't, then or later.
   */
  readonly hold: (said: (holds: boolean, why?: string) => void) => () => void
  readonly onBattery: () => boolean
}

/**
 * Holds this computer awake or lets it go as work, the person's choices and the power source change. `told` hears
 * whether the system refused the last hold, as that changes, and why.
 */
export const keepingAwake = (power: Power, told: (refused: boolean, why?: string) => void = () => undefined) => {
  let held: (() => void) | undefined
  let refused = false
  /* The system refused a hold while there was still reason to hold: asked again only once there's reason anew. */
  let gaveUp = false
  let working = false
  let wants = { keepAwake: false, awakeOnBattery: false }

  /*
   * What the system said of the hold that stands. A refused one is let go, and not asked for again until the hold is
   * wanted anew (work starts again, the switch is turned back on, the computer is plugged back in): a desktop that
   * takes a hold and then fails it would otherwise be asked, and say no, every minute.
   */
  const heard = (holds: boolean, why?: string) => {
    if (!holds) {
      held?.()
      held = undefined
      gaveUp = true
    }
    if (refused === !holds) return
    refused = !holds
    told(refused, why)
  }

  const settle = () => {
    // On battery is asked last: only while there is work to hold for, since the power source can't be read before the app is ready.
    const hold = working && wants.keepAwake && (wants.awakeOnBattery || !power.onBattery())
    if (!hold) gaveUp = false
    if (hold && held === undefined && !gaveUp) {
      // Only what the system says of this hold, while it is the one that stands.
      const mine = power.hold((holds, why) => {
        if (held === mine) heard(holds, why)
      })
      held = mine
    }
    if (!hold && held !== undefined) {
      held()
      held = undefined
    }
  }

  return {
    /** The runtime says whether work runs. */
    working: (now: boolean) => {
      working = now
      settle()
    },
    /** The person's choices, as kept. */
    wants: (now: { readonly keepAwake: boolean; readonly awakeOnBattery: boolean }) => {
      wants = { keepAwake: now.keepAwake, awakeOnBattery: now.awakeOnBattery }
      settle()
    },
    /** The computer went on battery or was plugged in; on Linux, the minute's look at it too. */
    powerChanged: settle,
    /** Whether it holds now. */
    holding: () => held !== undefined,
    /** Whether the system refused the last hold it was asked for. */
    refused: () => refused,
  }
}
