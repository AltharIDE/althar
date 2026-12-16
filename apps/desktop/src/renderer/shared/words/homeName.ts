import { words } from '@althar/words'
import { useEffect, useState } from 'react'

import type { HomeState, HomesHost } from '../../../homes/homes'
import { useServices } from '../../data/Services'
import { device } from './device'

/*
 * The home the window is on, by its state and as the window's words name
 * it: what several features say of where things are, as a merge landed, a
 * connection is kept or agents work (features/homes keeps the rest of
 * what the window's homes share).
 */

/** A slower first read never replaces a newer event: shared by the window's home and the overview. */
export const useFollowed = <A>(
  read: (() => Promise<A>) | undefined,
  follow: ((listener: (value: A) => void) => () => void) | undefined,
) => {
  const [value, setValue] = useState<A | null>(null)
  useEffect(() => {
    if (read === undefined || follow === undefined) return
    let live = true
    let events = 0
    const off = follow((next) => {
      events++
      if (live) setValue(next)
    })
    const readAt = events
    void read()
      .then((next) => {
        if (live && events === readAt) setValue(next)
      })
      .catch(() => undefined)
    return () => {
      live = false
      off()
    }
  }, [read, follow])
  return value
}

export const useHomeState = (homes: HomesHost | undefined): HomeState | null => useFollowed(homes?.state, homes?.onState)

/**
 * The home the window is on, as its words name it: another computer's by its name (runner-1), this one's as this
 * computer is named, in a sentence (`name`, this Mac) and at its start (`title`, This Mac).
 */
export const useHomeName = (): { readonly remote: boolean; readonly name: string; readonly title: string } => {
  const { client, host } = useServices()
  const state = useHomeState(host.homes)
  const remote = client.connection !== undefined
  if (!remote) return { remote, name: device.this, title: device.This }
  const name = state !== null && state.current.kind !== 'local' ? state.current.home.name : words.app.shared.homeName.thisHome
  return { remote, name, title: name === words.app.shared.homeName.thisHome ? words.app.shared.homeName.thisHomeTitle : name }
}
