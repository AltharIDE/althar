import {
  CLOUD_PICTURE_BYTES,
  type CloudAccount,
  type CloudPerson,
  type CloudPlace,
  type CloudProvider,
  type CloudSignInWays,
  codeWords,
  refusedAs,
} from '@althar/contracts'
import {
  type DeletingStage,
  PICTURE_TYPES,
  type ProfileProblems,
  type SignedInPlace,
  type SignInWay,
  yourAccountText,
} from '@althar/ui/screens'
import { datesIn, words } from '@althar/words'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef, useState } from 'react'

import { messageOf } from '../../data/client'
import { usePress } from '../../data/press'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { device } from '../words/device'
import { ago } from '../words/time'
import type { CloudSignInModel } from './useCloudSignIn'

/*
 * Settings › Your account, signed in: the person's Althar account as the runtime keeps it and the cloud says it. Each
 * change shows at once and is taken back, with its line where it was made, where the cloud refuses it: the name and
 * handle under their fields, the picture under it, a way in or a place under its list. Removing a way in and deleting
 * the account ask the person to prove it is them, as the cloud does: with a passkey, on a page the runtime opens in
 * their browser, after which coming back to the window tries again; or, with none, by signing in again, after which
 * it goes on by itself, once that sign-in is done, and only where it signed in to the same account: what can't be
 * taken back is bound to the account it was asked of, here and in the runtime.
 *
 * Picture changes reach the cloud in the order they were made: each waits for the one before, and one superseded
 * before it goes isn't sent, so the last one chosen, or removing it, is what the cloud keeps.
 */

/**
 * What the person did that waits on them proving it is them, and the account they did it on, by its id: nothing that
 * can't be taken back is asked without it.
 */
type Pending =
  | { readonly kind: 'delete'; readonly account: string }
  | { readonly kind: 'way'; readonly way: SignInWay; readonly account: string }

/** Waiting on the person to prove it is them: by a passkey in their browser, or by signing in again. */
export interface Proving {
  readonly pending: Pending
  readonly by: 'passkey' | 'signIn'
  /** Asked again of the cloud now. */
  readonly busy: boolean
  /** Signing in again started for it. */
  readonly started: boolean
  readonly problem?: string
}

const PROVIDER_NAMES: Readonly<Record<CloudProvider, string>> = { github: 'GitHub', google: 'Google', apple: 'Apple' }
/** A day as the person reads it: 5 January, and the year where it isn't this one, or where asked. */
export const dayOf = (iso: string, year = false, now: Date = new Date()): string => {
  const at = new Date(iso)
  if (Number.isNaN(at.getTime())) return ''
  const withYear = year || at.getFullYear() !== now.getFullYear()
  return at.toLocaleDateString(datesIn, { day: 'numeric', month: 'long', ...(withYear ? { year: 'numeric' } : {}) })
}

export const text = words.app.connections.cloudAccount

const METHOD_WORDS: Readonly<Record<string, string>> = text.methods

/** The ways in as rows: the passkeys, then the code by email, then the accounts elsewhere. */
export const wayRows = (ways: CloudSignInWays, now: Date = new Date()): ReadonlyArray<SignInWay> => [
  ...ways.passkeys.map((passkey): SignInWay => ({
    id: passkey.id,
    kind: 'passkey',
    title: passkey.name,
    note: passkey.lastUsedAt === undefined ? text.added(dayOf(passkey.addedAt, false, now)) : text.lastUsed(ago(passkey.lastUsedAt, now)),
  })),
  ...(ways.email === null ? [] : [{ id: 'email', kind: 'email', title: text.codeByEmail, note: ways.email } as const]),
  ...ways.providers.flatMap(({ provider, linkedAt }): ReadonlyArray<SignInWay> =>
    provider === 'unknown'
      ? []
      : [{ id: provider, kind: provider, title: PROVIDER_NAMES[provider], note: text.linked(dayOf(linkedAt, false, now)) }],
  ),
]

/** Where they're signed in as rows: here first, then the rest as the cloud lists them, newest first. */
export const placeRows = (places: ReadonlyArray<CloudPlace>, now: Date = new Date()): ReadonlyArray<SignedInPlace> =>
  [...places]
    .sort((a, b) => Number(b.here) - Number(a.here))
    .map((place): SignedInPlace => {
      const how = place.method === undefined || place.method === 'unknown' ? undefined : METHOD_WORDS[place.method]
      if (place.here)
        return {
          id: place.id,
          kind: 'here',
          title: place.device ?? device.This,
          note: text.here(device.This, dayOf(place.signedInAt, false, now)),
        }
      return place.via === 'browser'
        ? { id: place.id, kind: 'browser', title: text.browser, note: text.seen(ago(place.lastSeenAt, now), how) }
        : { id: place.id, kind: 'app', title: place.device ?? text.aComputer, note: text.seen(ago(place.lastSeenAt, now), how) }
    })

/** A file's bytes in base64, as the contract carries a picture. */
const base64Of = (file: File) =>
  new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(typeof reader.result === 'string' ? (reader.result.split(',')[1] ?? '') : '')
    reader.onerror = () => reject(reader.error ?? new Error('unreadable'))
    reader.readAsDataURL(file)
  })

const THIRTY_DAYS = 30 * 24 * 60 * 60 * 1000

export interface CloudAccountModel {
  /** Who is signed in; undefined until read. */
  readonly account: CloudAccount | undefined
  readonly problems: ProfileProblems
  /** Each says whether it went through. */
  readonly setName: (name: string) => Promise<boolean>
  readonly setHandle: (handle: string) => Promise<boolean>
  readonly choosePicture: (file: File) => void
  readonly removePicture: () => void
  readonly ways: { readonly rows: ReadonlyArray<SignInWay> | undefined; readonly failed?: string; readonly said?: string }
  readonly readWaysAgain: () => void
  readonly removeWay: (way: SignInWay) => void
  readonly addPasskey: () => void
  readonly places: { readonly rows: ReadonlyArray<SignedInPlace> | undefined; readonly failed?: string; readonly said?: string }
  readonly readPlacesAgain: () => void
  readonly signOutPlace: (place: SignedInPlace) => void
  /** Waiting on the person to prove it is them, for a way in or for deleting. */
  readonly proving: Proving | null
  readonly openProofPage: () => void
  /** Asks the cloud again, as they say they proved it. */
  readonly proveAgain: () => void
  readonly signInToProve: () => void
  readonly stopProving: () => void
  readonly deleting: {
    readonly stage: DeletingStage | null
    readonly on: string
    readonly problem?: string
    /** Under Delete, once its dialog is closed: why what was asked wasn't done. */
    readonly said?: string
  }
  readonly askDelete: () => void
  readonly deleteAccount: () => void
  readonly closeDelete: () => void
}

export function useCloudAccount(signIn: CloudSignInModel): CloudAccountModel {
  const { client } = useServices()
  const cache = useQueryClient()
  const press = usePress()
  const account = signIn.account
  const signedIn = account?.person != null
  const waysRead = useQuery({ ...reads(client).cloudSignInWays(), enabled: signedIn, retry: false })
  const placesRead = useQuery({ ...reads(client).cloudPlaces(), enabled: signedIn, retry: false })
  const [problems, setProblems] = useState<ProfileProblems>({})
  const [waysSaid, setWaysSaid] = useState<string>()
  const [placesSaid, setPlacesSaid] = useState<string>()
  const [proving, setProving] = useState<Proving | null>(null)
  // Deleting, asked of the account open as it was asked (`account`).
  const [deleting, setDeleting] = useState<{
    readonly open: boolean
    readonly busy: boolean
    readonly account?: string
    readonly problem?: string
  }>({ open: false, busy: false })
  const [deletingSaid, setDeletingSaid] = useState<string>()
  const [asked] = useState(() => Date.now())
  // The picture's changes, in the order they were made: the latest one's place, and the last one sent.
  const picturePress = usePress({ latest: true })
  const pictureTurn = useRef(0)
  const pictureSent = useRef<Promise<unknown>>(Promise.resolve())
  const accountId = account?.person?.id
  // Another account signed in, or none, while deleting was asked of one: what was asked of it closes, done for none.
  if (deleting.open && deleting.account !== accountId) {
    setDeleting({ open: false, busy: false })
    if (proving?.pending.kind === 'delete') setProving(null)
    setDeletingSaid(yourAccountText.anotherAccount)
  }

  /** How many changes of the name and the handle were made, and which was the last of each. */
  const changes = useRef({ count: 0, name: 0, handle: 0 })
  const person = (change: (was: CloudPerson) => CloudPerson) =>
    cache.setQueryData<CloudAccount>(keys.cloudAccount, (was) => (was?.person == null ? was : { ...was, person: change(was.person) }))
  const readAccountAgain = () => void cache.invalidateQueries({ queryKey: keys.cloudAccount, exact: true })
  const readWaysAgain = () => void cache.invalidateQueries({ queryKey: keys.cloudSignInWays, exact: true })
  const readPlacesAgain = () => void cache.invalidateQueries({ queryKey: keys.cloudPlaces, exact: true })

  const change = (field: 'name' | 'handle', value: string) => {
    const made = changes.current
    const mine = (made.count += 1)
    made[field] = mine
    return press({
      show: () => {
        setProblems((was) => ({ ...was, [field]: undefined }))
        person((was) => ({ ...was, [field]: value }))
      },
      send: () => client.changeCloudProfile(field === 'name' ? { name: value } : { handle: value }),
      kept: (kept) => {
        if (made.count === mine) person(() => kept)
      },
      back: (failure) => {
        // Changed since: its own answer has the account as the cloud keeps it, and why this one was refused is said only
        // of a field left as it was.
        if (made.count === mine) readAccountAgain()
        if (made[field] === mine) setProblems((was) => ({ ...was, [field]: messageOf(failure) }))
      },
    })
  }

  /** Opens the page where the person proves it is them, in their browser, through the runtime. */
  const openProofPage = () =>
    void client.confirmCloudIdentity({}).catch((failure: unknown) => {
      setProving((was) => (was === null ? was : { ...was, problem: messageOf(failure) }))
    })

  const sendOf = (pending: Pending): Promise<unknown> =>
    pending.kind === 'delete'
      ? client.scheduleCloudDeletion({ account: pending.account })
      : pending.way.kind === 'passkey'
        ? client.removeCloudPasskey({ passkeyId: pending.way.id, account: pending.account })
        : client.unlinkCloudProvider({ provider: pending.way.kind as CloudProvider, account: pending.account })

  /** Does what waits, the first time or again once the person says they proved it is them. */
  const attempt = (pending: Pending, again: boolean) =>
    void press({
      show: () => {
        setProving((was) => (was === null ? was : { ...was, busy: true, started: false }))
        setDeletingSaid(undefined)
        if (pending.kind === 'delete') setDeleting((was) => ({ ...was, busy: true, problem: undefined }))
        else {
          setWaysSaid(undefined)
          const gone = pending.way
          cache.setQueryData<CloudSignInWays>(keys.cloudSignInWays, (was) =>
            was === undefined
              ? was
              : {
                  ...was,
                  passkeys: was.passkeys.filter((passkey) => gone.kind !== 'passkey' || passkey.id !== gone.id),
                  providers: was.providers.filter((linked) => linked.provider !== gone.id),
                },
          )
        }
      },
      send: () => sendOf(pending),
      kept: (answer) => {
        setProving(null)
        if (pending.kind === 'delete') {
          setDeleting({ open: false, busy: false })
          person((was) => ({ ...was, deletion: answer as { readonly dueAt: string } }))
        } else readWaysAgain()
      },
      back: (failure) => {
        if (pending.kind === 'way') readWaysAgain()
        else setDeleting((was) => ({ ...was, busy: false }))
        const by = refusedAs(failure, 'CloudRefused', 'confirm')
          ? 'passkey'
          : refusedAs(failure, 'CloudRefused', 'sign_in_again')
            ? 'signIn'
            : null
        if (by === null) {
          setProving(null)
          if (pending.kind === 'delete') setDeleting({ open: true, busy: false, account: pending.account, problem: messageOf(failure) })
          else setWaysSaid(messageOf(failure))
          return
        }
        // Asked for proof the first time: the page opens at once in their browser.
        if (by === 'passkey' && !again) openProofPage()
        setProving({ pending, by, busy: false, started: false, ...(again ? { problem: messageOf(failure) } : {}) })
      },
    })

  // Proving it with a passkey happens in the browser: coming back to the window, it is asked again.
  const waitingOnPasskey = proving?.by === 'passkey' && !proving.busy ? proving.pending : null
  useEffect(() => {
    if (waitingOnPasskey === null) return
    const again = () => attempt(waitingOnPasskey, true)
    window.addEventListener('focus', again)
    return () => window.removeEventListener('focus', again)
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- asked again for what waits, as it is
  }, [waitingOnPasskey])

  // Signed in again to prove it, by the sign-in started for it: what waited goes on by itself, where it is the same
  // account, as the cloud names it. Left, or signed in to another, or to one it doesn't name, nothing goes on.
  const signedInAgain = proving?.by === 'signIn' && proving.started && !proving.busy ? signIn.done : null
  useEffect(() => {
    if (signedInAgain === null || proving === null) return
    signIn.cancel()
    if (signedInAgain.id === undefined || signedInAgain.id !== proving.pending.account) {
      setProving(null)
      if (proving.pending.kind === 'delete') {
        setDeleting({ open: false, busy: false })
        setDeletingSaid(yourAccountText.anotherAccount)
      } else setWaysSaid(yourAccountText.anotherAccount)
      return
    }
    attempt(proving.pending, true)
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- once, as the sign-in for it is done
  }, [signedInAgain])

  /**
   * A change of the picture, in its turn: shown at once, its file read at once (`read`), sent once the one before has
   * gone, and not at all where another was made meanwhile; only the latest one's answer is shown, and only its failure
   * taken back.
   */
  const changePicture = <R>(show: () => void, read: () => Promise<R>, send: (read: R) => Promise<CloudPerson>, done = () => {}) => {
    const turn = (pictureTurn.current += 1)
    const current = () => turn === pictureTurn.current
    void picturePress({
      show: () => {
        setProblems((was) => ({ ...was, picture: undefined }))
        show()
      },
      // Called as it is shown, so its place in line is taken at once. A file that can't be read still waits its turn, so
      // the one after it never goes before the one before it has.
      send: () => {
        const reading = read().then(
          (body) => ({ body }),
          (failure: unknown) => ({ failure }),
        )
        const sending = Promise.all([reading, pictureSent.current]).then(([was]) => {
          if ('failure' in was) throw was.failure
          return current() ? send(was.body) : null
        })
        pictureSent.current = sending.catch(() => undefined)
        return sending
      },
      kept: (kept) => {
        done()
        if (kept !== null && current()) person(() => kept)
      },
      back: (failure) => {
        done()
        readAccountAgain()
        setProblems((was) => ({ ...was, picture: messageOf(failure) }))
      },
    })
  }

  const ways = waysRead.data === undefined ? undefined : wayRows(waysRead.data)
  const places = placesRead.data === undefined ? undefined : placeRows(placesRead.data)
  const provingDelete = proving?.pending.kind === 'delete' ? proving : null
  const stage: DeletingStage | null =
    provingDelete !== null
      ? provingDelete.by === 'signIn'
        ? 'signIn'
        : provingDelete.busy
          ? 'confirming'
          : 'confirm'
      : deleting.open
        ? deleting.busy
          ? 'busy'
          : 'ask'
        : null
  const deletingProblem = provingDelete?.problem ?? deleting.problem

  return {
    account,
    problems,
    setName: (name) => change('name', name),
    setHandle: (handle) => change('handle', handle),
    choosePicture: (file) => {
      const wrong = !(PICTURE_TYPES as ReadonlyArray<string>).includes(file.type)
        ? codeWords({ _tag: 'CloudRefused', why: 'picture_unreadable' })
        : file.size > CLOUD_PICTURE_BYTES
          ? codeWords({ _tag: 'CloudRefused', why: 'picture_too_large' })
          : undefined
      if (wrong !== undefined) {
        setProblems((was) => ({ ...was, picture: wrong }))
        return
      }
      const shown = URL.createObjectURL(file)
      changePicture(
        () => person((was) => ({ ...was, picture: shown })),
        () => base64Of(file),
        (bodyBase64) => client.setCloudPicture({ mediaType: file.type as (typeof PICTURE_TYPES)[number], bodyBase64 }),
        () => URL.revokeObjectURL(shown),
      )
    },
    removePicture: () =>
      changePicture(
        () => person(({ picture: _picture, ...was }) => was),
        () => Promise.resolve(),
        () => client.removeCloudPicture({}),
      ),
    ways: {
      rows: ways,
      ...(waysRead.isError ? { failed: messageOf(waysRead.error) } : {}),
      ...(waysSaid === undefined ? {} : { said: waysSaid }),
    },
    readWaysAgain,
    removeWay: (way) => {
      if (way.kind === 'email') return
      if (accountId === undefined) {
        setWaysSaid(yourAccountText.accountUnread)
        readAccountAgain()
        return
      }
      attempt({ kind: 'way', way, account: accountId }, false)
    },
    addPasskey: () => {
      const page = waysRead.data?.addPasskey
      if (page !== undefined) window.open(page, '_blank', 'noopener')
    },
    places: {
      rows: places,
      ...(placesRead.isError ? { failed: messageOf(placesRead.error) } : {}),
      ...(placesSaid === undefined ? {} : { said: placesSaid }),
    },
    readPlacesAgain,
    signOutPlace: (place) =>
      void press({
        show: () => {
          setPlacesSaid(undefined)
          cache.setQueryData<ReadonlyArray<CloudPlace>>(keys.cloudPlaces, (was) => was?.filter((one) => one.id !== place.id))
        },
        send: () => client.endCloudPlace({ placeId: place.id }),
        back: (failure) => {
          readPlacesAgain()
          setPlacesSaid(messageOf(failure))
        },
      }),
    proving: proving?.pending.kind === 'way' ? proving : null,
    openProofPage,
    proveAgain: () => {
      if (proving !== null) attempt(proving.pending, true)
    },
    signInToProve: () => {
      setProving((was) => (was === null ? was : { ...was, started: true, problem: undefined }))
      signIn.signIn()
    },
    stopProving: () => {
      if (proving?.started === true) signIn.cancel()
      setProving(null)
    },
    deleting: {
      stage,
      on: dayOf(new Date(asked + THIRTY_DAYS).toISOString(), true),
      ...(deletingProblem === undefined ? {} : { problem: deletingProblem }),
      ...(deletingSaid === undefined ? {} : { said: deletingSaid }),
    },
    // Asked of the account open now, by its id: not yet read, nothing is asked.
    askDelete: () => {
      if (accountId === undefined) {
        setDeletingSaid(yourAccountText.accountUnread)
        readAccountAgain()
        return
      }
      setDeletingSaid(undefined)
      setDeleting({ open: true, busy: false, account: accountId })
    },
    // For the account the dialog was opened for: what waits on proof keeps it, so it goes on only for that one.
    deleteAccount: () => {
      if (provingDelete !== null) attempt(provingDelete.pending, true)
      else if (deleting.account !== undefined) attempt({ kind: 'delete', account: deleting.account }, false)
    },
    closeDelete: () => {
      if (proving?.started === true) signIn.cancel()
      setProving(null)
      setDeleting({ open: false, busy: false })
    },
  }
}
