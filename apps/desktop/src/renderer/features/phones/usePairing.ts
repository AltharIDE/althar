import { ApiError, type ClientPage, codeWords, type PhoneAccess, type RegisteredClient, refusedAs, touchesAny } from '@althar/contracts'
import type { PairedPhone, PairPhoneState } from '@althar/ui/setup'
import { words } from '@althar/words'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'

import { useServices, useWatch } from '../../data/Services'
import { useNow } from '../../shared/words/time'
import { pairedWords } from './days'
import { useApprovals } from './useApprovals'

/*
 * Pairing a phone with the window's workspace, wherever the window offers it (the
 * workspaces menu, Settings › Computers): whether phones reach the workspace, letting
 * them in where this window can, a code made as it opens and asked after
 * until a phone uses it or its five minutes run out, and the phones paired.
 * Every press shows its result at once; the workspace catches up behind, and a
 * refusal comes back in the window's words for its code, else in the workspace's.
 */

const text = words.app.connections.pairing

const STATUS_EVERY = 1_500
const ACCESS = ['phones', 'access'] as const
const DEVICES = ['phones', 'devices'] as const

/** A refusal in the window's words for its code, else the workspace's; one that says nothing, as the workspace not answering. */
const problemOf = (error: unknown) => {
  const said =
    error instanceof ApiError
      ? ((error.code === undefined ? undefined : codeWords(error.code)) ?? error.message)
      : error instanceof Error
        ? error.message
        : ''
  return said !== '' ? said : text.noAnswer
}
/**
 * Refusals that trying again won't change: this window may not make codes, as its workspace says, or as its own client says
 * before asking, where its workspace doesn't take them from it or doesn't have them, being older.
 */
const refused = (error: unknown) =>
  refusedAs(error, 'Forbidden') || refusedAs(error, 'WorkspaceKeeps') || refusedAs(error, 'WorkspaceLacks')

export const phoneOf = (device: RegisteredClient, now: string, fresh: ReadonlySet<string>): PairedPhone => ({
  id: device.deviceId,
  name: device.name,
  paired: pairedWords(device.createdAt, now),
  ...(fresh.has(device.deviceId) ? { fresh: true } : {}),
})

/** What pairs with a code (phones, and computers that connected the same way), and isn't taken off. */
const pairedOnly = (page: ClientPage) => page.clients.filter((device) => device.role === 'socket' && device.revokedAt === null)

/**
 * What the window's workspace has paired with a code, kept fresh, read again as its devices change, with Remove at
 * once. Each removal is held by its device until a fresh read from the workspace
 * no longer has it, so a read begun before the press can't bring it back, and
 * a refusal puts back only the device it was for. Not read where the window
 * may not pair one (`reads`), whose workspace wouldn't list them for it. Where
 * the screen says whether each approves (`approving`, as Settings › Computers
 * does), their approvals too (`useApprovals`).
 */
export function usePairedPhones(reads = true, approving = false) {
  const { client } = useServices()
  const queries = useQueryClient()
  const [fresh, setFresh] = useState<ReadonlySet<string>>(new Set())
  const [removing, setRemoving] = useState<ReadonlySet<string>>(new Set())
  const [problem, setProblem] = useState<string | null>(null)
  const devices = useQuery({
    queryKey: DEVICES,
    enabled: reads,
    queryFn: async () => {
      const all: RegisteredClient[] = []
      let after: string | undefined
      for (let page = 0; page < 10; page++) {
        const got = await client.listClientDevices({ limit: 100, ...(after === undefined ? {} : { after }) })
        all.push(...pairedOnly(got))
        if (got.next === null) break
        after = got.next
      }
      return all
    },
  })
  // A device paired or taken off from elsewhere, as from the phone itself: a change of the workspace's devices.
  useWatch((event) => {
    // Read afresh, the workspace may say anything of them.
    if (event._tag === 'SnapshotRequired' || (event._tag === 'Changed' && touchesAny(event, 'devices')))
      void queries.invalidateQueries({ queryKey: DEVICES })
  })
  const settled = (id: string) =>
    setRemoving((was) => {
      const next = new Set(was)
      next.delete(id)
      return next
    })
  const removal = useMutation({
    mutationFn: (deviceId: string) => client.revokeConnectionDevice({ deviceId }),
    onMutate: (id) => {
      setProblem(null)
      setRemoving((was) => new Set([...was, id]))
    },
    onError: (error, id) => {
      settled(id)
      setProblem(problemOf(error))
    },
    onSuccess: async (_done, id) => {
      // A read begun before the press is cancelled for a fresh one. The device shows again only once a fresh list
      // has landed; where that read fails, the list in hand still has it, so it stays hidden: the workspace took it off.
      const fresh = await queries
        .refetchQueries({ queryKey: DEVICES }, { throwOnError: true })
        .then(() => true)
        .catch(() => false)
      if (fresh) settled(id)
    },
  })
  const paired = (deviceId: string) => {
    setFresh((was) => new Set([...was, deviceId]))
    void queries.invalidateQueries({ queryKey: DEVICES })
  }
  const shown = devices.data?.filter((device) => !removing.has(device.deviceId)) ?? null
  // A list that couldn't be read says so, rather than looking like a workspace with no phones.
  const said = problem ?? (devices.isError && devices.data === undefined ? problemOf(devices.error) : null)
  const approvals = useApprovals(reads && approving)
  return { devices: shown, fresh, problem: said, remove: (id: string) => removal.mutate(id), paired, approvals }
}

/** One pairing, from opening to Done: what PairPhone shows, and what its presses do. */
export function usePairing(onPaired: (deviceId: string) => void) {
  const { client } = useServices()
  const queries = useQueryClient()
  // Each new code is a round of its own: Pair another phone, New code, Try again.
  const [round, setRound] = useState(0)
  const [paired, setPaired] = useState<{ round: number; device: string } | null>(null)
  const [ranOut, setRanOut] = useState<number | null>(null)
  const access = useQuery({ queryKey: ACCESS, queryFn: () => client.getPhoneAccess(), staleTime: 0, retry: false })
  const reachable = access.data !== undefined && access.data.origin !== null
  const made = useQuery({
    queryKey: ['phones', 'code', round],
    // Counted down from what the workspace says is left, never this window's clock against the workspace's.
    queryFn: async () => {
      const made = await client.createPairingCode()
      return { ...made, until: Date.now() + made.left }
    },
    enabled: reachable,
    // A code is made once for its round, never again behind the person's back.
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  })
  const letting = useMutation({
    mutationFn: () => client.setPhoneAccess({ on: true }),
    onSuccess: (now) => queries.setQueryData(ACCESS, now),
  })
  // Stop letting phones in: closed at once, open again with the workspace's reason if it refuses.
  const [shutProblem, setShutProblem] = useState<string | null>(null)
  const shutting = useMutation({
    mutationFn: () => client.setPhoneAccess({ on: false }),
    onMutate: () => {
      setShutProblem(null)
      const was = queries.getQueryData<PhoneAccess>(ACCESS)
      if (was !== undefined) queries.setQueryData<PhoneAccess>(ACCESS, { ...was, origin: null, on: false })
      return { was }
    },
    onError: (error, _none, context) => {
      queries.setQueryData(ACCESS, context?.was)
      setShutProblem(problemOf(error))
    },
    onSuccess: (now) => {
      queries.setQueryData(ACCESS, now)
      setRound((was) => was + 1)
    },
  })
  const code = made.data
  const done = paired !== null && paired.round === round ? paired : null
  const out = code !== undefined && done === null && ranOut !== round ? code : null
  const now = useNow(out !== null)
  const left = out === null ? 0 : Math.max(0, out.until - Date.parse(now))
  // Out until the workspace itself says it ran out: a phone may pair in its last second, after this window's count reached 0.
  const waiting = out
  useQuery({
    queryKey: ['phones', 'status', waiting?.tokenHash ?? null],
    enabled: waiting !== null,
    refetchIntervalInBackground: true,
    refetchInterval: STATUS_EVERY,
    gcTime: 0,
    queryFn: async () => {
      if (waiting === null) return null
      const status = await client.getPairingStatus({ tokenHash: waiting.tokenHash })
      if (status.state === 'paired') {
        setPaired({ round, device: status.device.name })
        onPaired(status.device.deviceId)
      } else if (status.state === 'expired') setRanOut(round)
      return status
    },
  })
  const again = () => {
    setRound((was) => was + 1)
    void queries.invalidateQueries({ queryKey: ACCESS })
  }
  const state: PairPhoneState =
    access.error !== null
      ? { kind: 'failed', problem: problemOf(access.error), again: !refused(access.error) }
      : access.data === undefined
        ? { kind: 'making' }
        : access.data.origin === null
          ? {
              kind: 'closed',
              switchable: access.data.switchable,
              letting: letting.isPending,
              ...(letting.error === null ? {} : { problem: problemOf(letting.error) }),
            }
          : made.error !== null
            ? { kind: 'failed', problem: problemOf(made.error), again: !refused(made.error) }
            : code === undefined
              ? { kind: 'making' }
              : done !== null
                ? { kind: 'paired', code: code.code, device: done.device }
                : waiting === null
                  ? { kind: 'expired', code: code.code, link: code.link }
                  : { kind: 'waiting', code: code.code, link: code.link, left }
  // Where phones reach the workspace, in a line: This Mac's by its name on the Wi-Fi.
  const host = access.data?.origin == null ? null : new URL(access.data.origin).hostname
  const reachSaid = (anywhere: boolean) =>
    host === null ? null : host.endsWith('.local') ? text.sameWifi(host, anywhere) : text.reach(host, anywhere)
  // Offered wherever phones are kept let in, the listener open or not (it may have failed to start).
  const on = access.data?.on === true && access.data.switchable
  return {
    state,
    letIn: () => letting.mutate(),
    again,
    reach: reachSaid(false),
    /** The same, where the relay is on too. */
    reachAnywhere: reachSaid(true),
    ...(on ? { shutOut: () => shutting.mutate() } : {}),
    shutProblem,
  }
}
