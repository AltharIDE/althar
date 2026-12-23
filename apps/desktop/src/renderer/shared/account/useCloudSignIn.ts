import type { CloudAccount, CloudPerson, CloudSignInState } from '@althar/contracts'
import type { AccountDoorStep } from '@althar/ui/screens'
import { words } from '@althar/words'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState } from 'react'

import { messageOf } from '../../data/client'
import { usePress } from '../../data/press'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'

/*
 * This computer's Althar account, as the door before the welcome and Settings › Your account show it: who is signed in,
 * and signing in by a code the browser confirms (the runtime's connections/cloudAccount.ts). Signing in shows at once,
 * its cells held while the runtime asks the cloud for a code; the window then asks how it stands each second, and
 * counts the code's time down between. Signed in, the account is set where every screen reads it. Signing out shows at
 * once too, and comes back, with a line, where it fails.
 */

/** What Settings' address asks of Your account to start signing in, as the window's bar does: /settings/account?signIn=althar. */
export const CLOUD_SIGN_IN = 'althar'

const text = words.app.connections.cloudSignIn

/** How often the window asks how a sign-in stands. */
const POLL = 1_000

/** A sign-in under way: its id once the runtime gave one, how it stands, and the code it showed last, to dim once it runs out. */
interface Flow {
  readonly id: string | null
  readonly state: CloudSignInState
  readonly shown: string | null
}

/** A flow moved on to how it stands now, keeping the code it showed. */
const moved = (was: Flow, state: CloudSignInState): Flow => ({
  id: was.id,
  state,
  shown: state.state === 'code' ? state.code : was.shown,
})

export interface CloudSignInModel {
  /** Where it stands, as the door and Settings draw it. */
  readonly step: AccountDoorStep
  /** Who is signed in; undefined until read. */
  readonly account: CloudAccount | undefined
  /** Who the sign-in started here signed in, once it is done; null before, and once it is left. */
  readonly done: CloudPerson | null
  readonly signIn: () => void
  readonly openPage: () => void
  readonly cancel: () => void
  readonly signOut: () => void
}

/** What is left of a code, as the person reads it: 9:41. */
export const leftOf = (expiresAt: string, now: number): string => {
  const seconds = Math.max(0, Math.ceil((Date.parse(expiresAt) - now) / 1000))
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
}

/** A sign-in's state as the door draws it, with the code it showed last, for when it runs out. */
export const stepOf = (state: CloudSignInState, shown: string | null, now: number): AccountDoorStep => {
  switch (state.state) {
    case 'starting':
      return { kind: 'starting' }
    case 'code':
      return { kind: 'code', code: state.code, left: leftOf(state.expiresAt, now) }
    case 'expired':
      return shown === null ? { kind: 'failed', said: text.ranOut } : { kind: 'ranOut', code: shown }
    case 'stopped':
      return { kind: 'stopped' }
    case 'done':
      return { kind: 'signedIn', name: state.person.name, email: state.person.email }
    case 'failed':
      return { kind: 'failed', said: state.message }
    default:
      return { kind: 'failed', said: text.unknown }
  }
}

export function useCloudSignIn(): CloudSignInModel {
  const { client } = useServices()
  const cache = useQueryClient()
  const account = useQuery(reads(client).cloudAccount()).data
  const [flow, setFlow] = useState<Flow | null>(null)
  // The clock the code's time is counted by: set as a sign-in starts, and each second while its code is shown.
  const [now, setNow] = useState(0)
  const press = usePress()
  const state = flow?.state.state

  // Asked each second while it waits on the cloud or the browser; what comes after it leaves is passed over.
  const id = flow?.id ?? null
  const waiting = state === 'starting' || state === 'code'
  useEffect(() => {
    if (id === null || !waiting) return
    let gone = false
    const ask = () =>
      void client.getCloudSignIn({ flowId: id }).then(
        (next) => {
          if (gone) return
          setNow(Date.now())
          setFlow((was) => (was?.id === id ? moved(was, next) : was))
        },
        () => undefined,
      )
    const timer = setInterval(ask, POLL)
    return () => {
      gone = true
      clearInterval(timer)
    }
  }, [client, id, waiting])

  // The code's time, counted down between asks.
  useEffect(() => {
    if (state !== 'code') return
    const tick = () => setNow(Date.now())
    tick()
    const timer = setInterval(tick, POLL)
    return () => clearInterval(timer)
  }, [state])

  // Signed in: every screen that reads the account has it at once.
  const person = flow?.state.state === 'done' ? flow.state.person : null
  useEffect(() => {
    if (person !== null) cache.setQueryData<CloudAccount>(keys.cloudAccount, { person })
  }, [cache, person])

  const leave = (flowId: string | null) => {
    if (flowId !== null) void client.cancelCloudSignIn({ flowId }).catch(() => undefined)
  }

  const step: AccountDoorStep =
    flow !== null
      ? stepOf(flow.state, flow.shown, now)
      : account?.person != null
        ? { kind: 'signedIn', name: account.person.name, email: account.person.email }
        : { kind: 'door' }

  return {
    step,
    account,
    done: person,
    signIn: () => {
      leave(id)
      void press({
        show: () => setFlow({ id: null, state: { state: 'starting' }, shown: null }),
        send: () => client.startCloudSignIn({}),
        // Left before the runtime answered: the sign-in it started stops too.
        kept: (started) => {
          setNow(Date.now())
          setFlow((was) => {
            if (was === null || was.id !== null || was.state.state !== 'starting') {
              leave(started.flowId)
              return was
            }
            return moved({ ...was, id: started.flowId }, started.state)
          })
        },
        back: (failure) => setFlow({ id: null, state: { state: 'failed', message: messageOf(failure) }, shown: null }),
      })
    },
    openPage: () => {
      if (flow?.state.state === 'code') window.open(flow.state.link, '_blank')
    },
    cancel: () => {
      leave(id)
      setFlow(null)
    },
    signOut: () =>
      void press({
        show: () => {
          setFlow(null)
          cache.setQueryData<CloudAccount>(keys.cloudAccount, { person: null })
        },
        send: () => client.signOutOfCloud({}),
        back: () => void cache.invalidateQueries({ queryKey: keys.cloudAccount }),
      }),
  }
}
