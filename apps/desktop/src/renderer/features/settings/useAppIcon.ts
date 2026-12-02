import { useEffect, useRef, useState } from 'react'

import { usePress } from '../../data/press'
import { useServices } from '../../data/services'
import { shownIcon } from '../../../main/appIcons'
import type { AppIcon } from '../../shared/appIcons'

/*
 * The app's icon, as Settings shows and changes it. A new choice shows at
 * once. If the main process can't keep it, and it is still the latest, the
 * last icon that was kept comes back and the view says so; a choice already
 * replaced fails quietly. Where there is no Dock, there is no icon to choose;
 * one it doesn't know, or a season's that is over, shows as Cobalt.
 */

export interface AppIconModel {
  /** The icon chosen, or null until the main process says, and where there is no Dock. */
  readonly icon: AppIcon | null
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

  return { icon, failed, choose }
}
