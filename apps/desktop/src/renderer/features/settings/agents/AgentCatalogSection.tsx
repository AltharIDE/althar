import { useQuery } from '@tanstack/react-query'
import { type ReactNode, useEffect, useRef, useState } from 'react'

import type { AcpCatalog, AcpSavedConnection } from '@althar/contracts'
import { AgentCatalog, type AcpConnectionDraft } from '@althar/ui/setup'

import { messageOf } from '../../../data/client'
import { keys } from '../../../data/reads'
import { useServices } from '../../../data/Services'
import type { StartModel } from '../../start/useStart'

const key = keys.agentCatalog
type Pending = { readonly value: AcpSavedConnection | null; readonly revision: number | null; readonly token: symbol }

/** Changes stay visible until a read at their acknowledged revision arrives. Older reads cannot undo a press. */
export function AgentCatalogSection({
  start,
  active = true,
  children,
}: {
  start: StartModel
  active?: boolean
  /** First in the section: the agents Althar runs that aren't on the home yet. */
  children?: ReactNode
}) {
  const { client, cache } = useServices()
  const newest = useRef<AcpCatalog | undefined>(undefined)
  const [pending, setPending] = useState<Readonly<Record<string, Pending>>>({})
  const [error, setError] = useState<string | null>(null)
  // The command being saved, by the change that saves it: another's answer leaves it under way.
  const [saving, setSaving] = useState<symbol | null>(null)
  const [refreshing, setRefreshing] = useState(false)
  const take = (next: AcpCatalog) => {
    if (newest.current !== undefined && newest.current.revision > next.revision) return newest.current
    newest.current = next
    return next
  }
  const read = useQuery({
    queryKey: key,
    queryFn: async () => take(await client.getAgentCatalog()),
    refetchOnMount: 'always',
    refetchInterval: (query) =>
      query.state.data?.refreshing === true ||
      query.state.data?.connections.some((one) => one.state === 'checking') === true ||
      Object.keys(pending).length > 0
        ? 1000
        : false,
  })
  const data = read.data
  const ready = data?.connections
    .filter((one) => one.state === 'ready')
    .map((one) => `${one.connection.id}:${one.version}`)
    .join(',')
  const recheck = start.recheck
  const previousReady = useRef<string | undefined>(undefined)
  useEffect(() => {
    if (ready === undefined) return
    const previous = previousReady.current
    previousReady.current = ready
    if (previous !== undefined && previous !== ready) void recheck()
  }, [ready, recheck])
  useEffect(() => {
    if (data === undefined) return
    setPending((now) => {
      const left = Object.entries(now).filter(([, change]) => change.revision === null || data.revision < change.revision)
      return left.length === Object.keys(now).length ? now : Object.fromEntries(left)
    })
  }, [data])
  const connections = new Map((data?.connections ?? []).map((one) => [one.connection.id, one]))
  for (const [id, change] of Object.entries(pending)) {
    if (change.revision !== null && data !== undefined && data.revision >= change.revision) continue
    if (change.value === null) connections.delete(id)
    else connections.set(id, change.value)
  }
  const change = (
    id: string,
    value: AcpSavedConnection | null,
    action: () => Promise<number>,
    { token = Symbol(), done }: { token?: symbol; done?: (() => void) | undefined } = {},
  ) => {
    setError(null)
    setPending((now) => ({ ...now, [id]: { value, revision: null, token } }))
    void action()
      .then(
        (revision) => {
          setPending((now) => (now[id]?.token === token ? { ...now, [id]: { value, revision, token } } : now))
          done?.()
          void cache.invalidateQueries({ queryKey: key })
        },
        (failure: unknown) => {
          setError(messageOf(failure))
          setPending((now) => Object.fromEntries(Object.entries(now).filter(([one, entry]) => one !== id || entry.token !== token)))
        },
      )
      .finally(() => setSaving((now) => (now === token ? null : now)))
  }
  const save = (connection: AcpConnectionDraft, done?: () => void) => {
    const token = Symbol()
    setSaving(token)
    change(connection.id, { connection, state: 'unchecked', version: null, reason: null }, () => client.saveAcpConnection({ connection }), {
      token,
      done,
    })
  }
  return (
    <AgentCatalog
      active={active}
      items={data?.items ?? []}
      connections={[...connections.values()]}
      saving={saving !== null}
      refreshing={refreshing || data?.refreshing === true}
      problem={data?.problem ?? null}
      error={error ?? (read.error === null ? null : messageOf(read.error))}
      onSave={save}
      onCheck={(id) => {
        const value = connections.get(id)
        if (value !== undefined)
          change(id, { ...value, state: 'checking', reason: null, version: null }, () => client.checkAcpConnection({ agentId: id }))
      }}
      onRemove={(id) => change(id, null, () => client.removeAcpConnection({ agentId: id }))}
      onRefresh={() => {
        setRefreshing(true)
        setError(null)
        void client
          .getAgentCatalog({ refresh: true })
          .then(
            (next) => {
              cache.setQueryData(key, take(next))
              void cache.invalidateQueries({ queryKey: key })
            },
            (failure: unknown) => setError(messageOf(failure)),
          )
          .finally(() => setRefreshing(false))
      }}
      onGuide={(url) => {
        window.open(url, '_blank', 'noopener')
      }}
    >
      {children}
    </AgentCatalog>
  )
}
