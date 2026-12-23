import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { useEffect, useState } from 'react'

import { type UpdateKind, type UpdateRow, Updates } from '@althar/ui/chrome'
import { fleetUpdate } from '@althar/ui/setup'

import { LAST_WITHOUT_HOME_SETTINGS, newer } from '../../../workspaces/workspaces'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { useUpdate } from '../../shared/window/useUpdate'
import { updating, updatingWorkersOf, usePressed, useWorkerReleases, useWorkerUpdates } from '../../shared/computers/workerUpdates'
import { useWorkspaceName, useWorkspaceUpdating } from '../workspaces/useWorkspaces'
import { hideUpdate, useHiddenUpdates } from './hidden'
import { appRow, homeRow, whereStill, workersRow } from './rows'

/*
 * Every update in the window's bar, left of CPU and MEM, under one glyph
 * (the kit's Updates), in place of Althar's own line: Althar's update on this
 * computer; the window's workspace's, where that's another computer and a newer
 * release is out; and the workspace's workers', against the release it brings
 * them to, its own. The workers are read once a minute, and every few seconds while
 * an update of theirs is asked for or under way. Each row is put aside until
 * its next release; with none left, the bar says for a moment where they
 * still are, a way there.
 */

/** The workers are read this often for their updates, and this often while one is under way. */
const QUIET = 60_000
const WATCHING = 3_000
/** How long the bar says where updates put aside still are. */
const STILL = 4_000

export function BarUpdates() {
  const { client, host } = useServices()
  const navigate = useNavigate()
  const app = useUpdate()

  // The window's workspace, where it's another computer: its release against the newest.
  const { remote, name } = useWorkspaceName()
  const workspaces = host.workspaces
  const homeVersion = useQuery({ ...reads(client).status(), enabled: remote }).data?.appVersion
  const workspaceNews = useQuery({
    queryKey: ['workspaces', 'hostRelease', 0],
    queryFn: () => workspaces?.release?.(false) ?? Promise.resolve(null),
    enabled: remote && workspaces?.release !== undefined,
    staleTime: 5 * 60_000,
    retry: false,
  }).data
  const workspaceNewest = workspaceNews?.newest ?? null
  const workspaceBehind = remote && homeVersion !== undefined && workspaceNewest !== null && newer(workspaceNewest, homeVersion)
  const workspace = useWorkspaceUpdating(workspaceBehind, undefined, homeVersion ?? LAST_WITHOUT_HOME_SETTINGS)
  const [asking, setAsking] = useState(false)

  // The workspace's workers, against the release it brings them to.
  const workersRead = useQuery({
    queryKey: keys.workers,
    queryFn: () => client.getWorkers(),
    refetchInterval: (query) => (updating(query.state.data) ? WATCHING : QUIET),
    refetchIntervalInBackground: false,
    staleTime: 0,
    retry: false,
  })
  const workers = workersRead.data ?? null
  const releases = useWorkerReleases(workers)
  const pressed = usePressed()
  const updates = useWorkerUpdates()
  const list = updatingWorkersOf(workers, releases, pressed)
  const counted = list.filter((one) => one.update !== undefined).length

  const hidden = useHiddenUpdates()
  const [still, setStill] = useState<UpdateKind | null>(null)
  useEffect(() => {
    if (still === null) return
    const gone = setTimeout(() => setStill(null), STILL)
    return () => clearTimeout(gone)
  }, [still])

  const versions: Record<UpdateKind, string> = {
    app: app.ready?.version ?? '',
    workspace: workspaceNewest ?? '',
    workers: releases.workspace ?? releases.published ?? '',
  }
  const rows = [
    appRow(app.ready),
    remote
      ? homeRow({
          name,
          newest: workspaceBehind ? workspaceNewest : null,
          offer: workspace.offer,
          onUpdate: workspace.onUpdate,
          onCancelUpdate: workspace.onCancelUpdate,
          asking,
          onAsk: setAsking,
        })
      : null,
    workersRow(fleetUpdate(list), counted, updates.update, updates.cancel, (ids) => updates.update(ids, true)),
  ].filter((row): row is UpdateRow => row !== null && !(row.hides && hidden[row.kind] === versions[row.kind]))

  const place = still === null ? null : whereStill[still]
  return (
    <Updates
      rows={rows}
      onHide={(kind) => {
        hideUpdate(kind, versions[kind])
        if (rows.every((row) => row.kind === kind)) setStill(kind)
      }}
      still={
        place === null
          ? null
          : { where: place.where, onShow: () => void navigate({ to: '/settings/$section', params: { section: place.section } }) }
      }
      {...(app.check === undefined ? {} : { onCheck: app.check, checking: app.checking })}
    />
  )
}
