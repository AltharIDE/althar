import { useEffect, useRef, useState } from 'react'

import { usePress } from '../../../data/press'
import { useServices } from '../../../data/Services'
import { nextEnd, shownIcon } from '../../../../main/system/appIcons'
import { type AppIcon, type AppIconChoice, appIcons } from '../../../shared/window/appIcons'

/*
 * The app's icon, as Settings shows and changes it. A new choice shows at
 * once. If the main process can't keep it, and it is still the latest, the
 * last icon that was kept comes back and the view says so; a choice already
 * replaced fails quietly. Where there is no Dock, there is no icon to choose;
 * one it doesn't know, or a season's that is over, shows as Cobalt.
 */

export interface AppIconModel {
  /** The icon chosen, or null until the main process says, and where there is no Dock; Cobalt once a season's chosen is over. */
  readonly icon: AppIcon | null
  /** The icons offered now: a season's leave the moment it ends, while Settings stays open through it. */
  readonly offered: ReadonlyArray<AppIconChoice>
  /** The last choice couldn't be kept. */
  readonly failed: boolean
  readonly choose: (icon: AppIcon) => void
}

export const useAppIcon = (): AppIconModel => {
  const { host } = useServices()
  const [icon, setIcon] = useState<AppIcon | null>(null)
  const [failed, setFailed] = useState(false)
  // Choices in the order they were made, and the newest of them that was kept: the Dock shows that one.
  const press = usePress({ latest: true })
  const kept = useRef<{ readonly icon: AppIcon | null; readonly at: number }>({ icon: null, at: 0 })
  // The time the choices are offered for, moved on at each season's end. A timer waits no more than about 24 days at once, so a longer wait is taken in turns.
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    const ends = nextEnd(now)
    if (ends === undefined) return
    const timer = setTimeout(() => setNow(new Date()), Math.max(0, Math.min(ends.getTime() - Date.now(), 2 ** 31 - 1)))
    return () => clearTimeout(timer)
  }, [now])

  useEffect(() => {
    let live = true
    const read = (next: AppIcon) => {
      if (!live) return
      kept.current = { icon: next, at: 0 }
      setIcon(next)
    }
    void host.appIcon().then(
      (answer) => answer !== null && read(shownIcon(answer)),
      () => read('cobalt'),
    )
    return () => {
      live = false
    }
  }, [host])

  const choose = (next: AppIcon) =>
    void press({
      show: () => {
        setIcon(next)
        setFailed(false)
      },
      send: () => host.setAppIcon(next),
      kept: (_, at) => {
        if (at > kept.current.at) kept.current = { icon: next, at }
      },
      back: () => {
        setIcon(kept.current.icon)
        setFailed(true)
      },
    })

  return { icon: icon === null ? null : shownIcon(icon, now), offered: appIcons(now), failed, choose }
}
