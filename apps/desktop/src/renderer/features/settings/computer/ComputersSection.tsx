import { useQuery } from '@tanstack/react-query'
import { type ReactNode, useCallback, useEffect, useState } from 'react'

import { MOST_AT_ONCE } from '@althar/contracts'
import { fewerOf } from '@althar/ui/chrome'
import { Button, Problem } from '@althar/ui/primitives'
import {
  AddWorkerByHandDialog,
  AddWorkerDialog,
  AgentsAtOnce,
  Computers,
  HOME,
  PairPhoneTile,
  PhoneList,
  SettingGroup,
  SettingList,
} from '@althar/ui/setup'
import { words } from '@althar/words'

import { reads } from '../../../data/reads'
import { useServices } from '../../../data/Services'
import { useNow } from '../../../shared/words/time'
import { usePlaces } from '../../../shared/computers/usePlaces'
import {
  checkedAgents,
  checkedUnready,
  checkedWorker,
  computerWorkerOf,
  useRemoveWorker,
  useWorkerTasks,
  removedViewOf,
  useWorkerCheck,
  useWorkerProjects,
  useWorkerAtOnce,
  useWorkerReach,
  useWorkersRead,
  useWorkerSignIn,
} from '../../../shared/computers/useWorkers'
import { awayFactsOf, awayLineOf, awayViewOf } from '../../../shared/computers/workerReach'
import { usePressed, useWorkerRelease, useWorkerUpdates, withIntents, workerUpdateOf } from '../../../shared/computers/workerUpdates'
import { useAddWorker } from './useAddWorker'
import { workspacesUi, useWorkspacesUi } from '../../workspaces/useWorkspaces'
import { useWindowWorkspace } from '../../workspaces/windowWorkspace'
import { PhonesDialog } from '../../phones/PhonesDialog'
import { phoneOf, usePairedPhones } from '../../phones/usePairing'
import { ComputersRelay, RelayOfferHere } from '../../../shared/relay/RelayPlaces'
import type { StartModel } from '../../start/useStart'
import { EVERY, glanceOf, SLOTS } from '../../tabs/useLoad'
import s from '../setting/Settings.module.css'
import { text } from '../setting/text'
import { useAgentsAtOnce } from './useAgentsAtOnce'
import { WorkspaceSettings } from './WorkspaceSettings'
import { device } from '../../../shared/words/device'

/*
 * Settings › Computers: where the workspace's agents run (ADR-103). The workspace, with
 * its readings as its load popover has them and, opened out, its Agents at
 * once; its workers, each where it stands, opened out to what it runs, what
 * it has free, what it is, and taking it out; and Add a worker, which says
 * what it takes. What is opened out is in the address (`worker`), so the
 * popover's row for a worker opens it here. The workspace is read every three
 * seconds while the section shows, as the meter reads it; so are its workers.
 * Althar Cloud's line and page (the kit's `CloudLine`, `CloudPage`) join it
 * once a workspace has Althar Cloud; none has yet. It is the window's workspace it
 * reads: in a window on a Linux workspace, that workspace by its name. Adding a worker
 * (`useAddWorker`), picking its projects and taking it out are where this
 * connection may; its agents sign in from here over the SSH address it was
 * set up at. A workspace that takes workers only by its operator's certificates
 * gets the commands that add one by hand.
 * Under them, the phones paired with the workspace, each with Remove and, where this
 * window may let it, whether it approves, and Pair a phone…, the Computers menu's own dialog; in a window that may not pair one,
 * where that's done instead. Add a worker…, from that menu, opens its dialog
 * here.
 */

export function ComputersSection({
  start,
  opened,
  onOpen,
  onTask,
  folders,
}: {
  start: StartModel
  /** The computer opened out: the workspace (`HOME`) or a worker, by its id; null for all of them. */
  opened: string | null
  onOpen: (id: string | null) => void
  onTask?: ((threadId: string) => void) | undefined
  /** A workspace's finished tasks' folders, on its disk: under it, opened out, after its agents at once. */
  folders?: ReactNode
}) {
  const { client, host } = useServices()
  const reading = useQuery({
    queryKey: ['load'],
    queryFn: () => client.getLoad(),
    refetchInterval: EVERY,
    refetchIntervalInBackground: false,
    staleTime: 0,
    retry: false,
  })
  const places = usePlaces(true)
  const workersRead = useWorkersRead(true)
  // What was pressed, held over the reads until one confirms it.
  const pressed = usePressed()
  const workerAtOnce = useWorkerAtOnce(withIntents(workersRead.data ?? null, pressed.intents))
  // Each worker's Agents at once as chosen, over reads until one says it.
  const workers = workerAtOnce.shown
  const picking = useWorkerProjects()
  const signing = useWorkerSignIn()
  const checking = useWorkerCheck()
  const reaching = useWorkerReach()
  // Each worker's update, against the release its workspace brings it to: asked from here, or from the bar's Updates.
  const newest = useWorkerRelease(workersRead.data)
  const updates = useWorkerUpdates()
  const atOnce = useAgentsAtOnce()
  const [adding, setAdding] = useState(false)
  // Add a worker…, from the Computers menu: open here as the section shows.
  const { addWorker } = useWorkspacesUi()
  useEffect(() => {
    if (!addWorker) return
    workspacesUi.set({ addWorker: false })
    setAdding(true)
  }, [addWorker])
  const [pairing, setPairing] = useState(false)
  const here = useWindowWorkspace()
  // Once a worker is out, what came of it taking itself off its computer, asked over SSH where this window may reach it.
  const removing = useRemoveWorker(here.canManageWorkers ? host.workers : undefined)
  // The tasks on the worker opened out, which its Remove names and moves back.
  const onWorker = useWorkerTasks(opened !== null && opened !== HOME && here.canManageWorkers ? opened : null)
  const removedNow = removing.confirmed
  const phones = usePairedPhones(here.canPair, true)
  const { approvals } = phones
  const now = useNow(false)
  const projects = useQuery({ ...reads(client).projects(), enabled: here.canManageWorkers })
  const allProjects = (projects.data?.projects ?? []).map((project) => ({ id: project.id, name: project.name }))
  const added = useCallback(
    (workerId: string) => {
      setAdding(false)
      onOpen(workerId)
    },
    [onOpen],
  )
  const adder = useAddWorker({
    open: adding,
    here: !here.standalone,
    workspace: here.name,
    workers,
    onClose: () => setAdding(false),
    added,
  })
  const workspaceAgents = start.status?.agents ?? []
  const names = new Map(workspaceAgents.map((agent) => [agent.id, agent.name]))
  // Its agents sign in over the SSH address the workspace gives, with the person's own SSH: only from a window that may manage
  // the workspace's workers, as this computer's own workspace or one reached over SSH is, never one paired over the network.
  const signsIn = host.workers !== undefined && here.canManageWorkers
  const confirmed = signing.confirmed
  const checked = checking.confirmed
  const reconnected = reaching.confirmed
  useEffect(() => {
    if (workers === null) return
    confirmed(workers.workers)
    checked(workers.workers)
    reconnected(workers.workers)
    removedNow(workers.workers)
  }, [checked, confirmed, reconnected, removedNow, workers])
  // A worker opened out that isn't connected is asked at once whether it reaches its workspace, where this window can reach it
  // over SSH: its view opens on why, rather than on a press.
  const openedWorker = workers?.workers.find((one) => one.workerId === opened)
  const askable = signsIn && openedWorker !== undefined && !openedWorker.connected && openedWorker.ssh !== undefined
  const ask = reaching.ask
  const askedAlready = openedWorker !== undefined && reaching.asked.has(openedWorker.workerId)
  const homeAddresses = workers?.addresses
  useEffect(() => {
    if (askable && !askedAlready && openedWorker !== undefined) ask(openedWorker, homeAddresses)
  }, [ask, askable, askedAlready, homeAddresses, openedWorker])
  const reachWords = { workspace: here.name, addresses: workers?.addresses }
  return (
    <>
      {/* Reach this computer from anywhere, in this computer's own window: at the head of Computers, slim once it's on. */}
      {!here.standalone && <ComputersRelay />}
      <Computers
        workspace={{ name: here.name, load: reading.data === undefined ? null : glanceOf(reading.data), agents: places }}
        workers={
          workers === null
            ? null
            : {
                enabled: workers.enabled,
                // One being removed stays off the list over every read, until a read no longer lists it.
                list: workers.workers
                  .filter((one) => !removing.hidden.has(one.workerId))
                  .map((one) => {
                    const update = workerUpdateOf(one, newest, pressed.refused.get(one.workerId), pressed.cancelRefused.get(one.workerId))
                    const check = checking.checks.get(one.workerId)
                    const shown = computerWorkerOf(
                      checkedWorker(
                        signing.held.has(one.workerId) ? { ...one, signedIn: signing.held.get(one.workerId) ?? [] } : one,
                        check,
                      ),
                      (id) => names.get(id) ?? id,
                      signsIn,
                      workspaceAgents,
                    )
                    const unready = checkedUnready(shown.unready, check, shown.name)
                    // Not connected: never, or since when, and why where it was asked.
                    const asked = reaching.asked.get(one.workerId)
                    const facts = {
                      ...awayFactsOf(one),
                      found: asked?.found,
                      checking: asked?.checking,
                      checkedAt: asked?.at,
                    }
                    const line = one.connected ? undefined : awayLineOf(here.name, facts)
                    return {
                      ...shown,
                      agents: checkedAgents(shown.agents, check, shown.name),
                      ...(one.connected
                        ? {}
                        : {
                            away: {
                              never: facts.never,
                              ...(line === undefined ? {} : { line }),
                              reach: awayViewOf({ ...reachWords, name: shown.name }, facts),
                            },
                          }),
                      ...(unready === undefined ? {} : { unready }),
                      ...(one.release === undefined ? {} : { release: one.release }),
                      ...(update === undefined ? {} : { update }),
                    }
                  }),
              }
        }
        opened={opened}
        onOpen={onOpen}
        {...(askable ? { onReach: () => openedWorker !== undefined && reaching.ask(openedWorker, homeAddresses) } : {})}
        onAdd={() => setAdding(true)}
        onRemove={(id, stopWork) => {
          const worker = workersRead.data?.workers.find((one) => one.workerId === id)
          if (worker === undefined) return
          onOpen(null)
          // Stopping its work only where its dialog said so: refused just now as its leads are at work there, it does.
          removing.remove(worker, stopWork)
        }}
        removeTasks={
          onWorker.tasks?.state === 'read'
            ? {
                state: 'read',
                tasks: onWorker.tasks.tasks.map((task) => ({
                  // By its thread, as the worker's own tasks are, so one at work there is told apart.
                  id: task.threadId,
                  title: task.title,
                  project: task.project,
                  on: task.on === 'planned' ? ('planned' as const) : ('placed' as const),
                })),
              }
            : onWorker.tasks
        }
        onRetryRemoveTasks={onWorker.retry}
        removeRefusedAtWork={removing.working}
        removed={removing.removed.map(removedViewOf)}
        onDismissRemoved={removing.dismiss}
        canRemove={here.canManageWorkers}
        {...(here.olderWorkspace ? { text: { removeElsewhere: text.olderWorkspace } } : {})}
        onTask={onTask}
        {...(here.canManageWorkers ? { onAtOnce: workerAtOnce.set } : {})}
        onUpdate={updates.update}
        onCancelUpdate={updates.cancel}
        onUpdateAnyway={(ids) => updates.update(ids, true)}
        {...(newest === null ? {} : { newest })}
        allProjects={allProjects}
        {...(here.canManageWorkers
          ? {
              onProjects: (workerId: string, ids: readonly string[]) =>
                picking.set(
                  workerId,
                  allProjects.filter((project) => ids.includes(project.id)),
                ),
            }
          : {})}
        {...(!signsIn
          ? {}
          : {
              onSignIn: (workerId: string, agent: string) => {
                const worker = workers?.workers.find((one) => one.workerId === workerId)
                if (worker !== undefined) signing.start(worker, agent)
              },
              signingIn: signing.signingIn,
              onPaste: signing.paste,
              onCheckSignIn: signing.check,
              onCancelSignIn: signing.cancel,
              onCheckWorker: (workerId: string) => {
                const worker = workers?.workers.find((one) => one.workerId === workerId)
                if (worker !== undefined) checking.check(worker)
              },
              onOpenLink: (url: string) => window.open(url, '_blank', 'noopener'),
            })}
        workspaceSettings={
          atOnce === null && folders === undefined ? null : (
            <WorkspaceSettings>
              {atOnce !== null && (
                <SettingList>
                  <AgentsAtOnce
                    count={atOnce.atOnce.count}
                    own={atOnce.atOnce.own !== null}
                    machine={atOnce.atOnce.machine}
                    most={MOST_AT_ONCE}
                    onChange={atOnce.set}
                    disabled={!atOnce.canSet}
                    fewer={places === null ? null : fewerOf(places)}
                    // Named by the workspace it's about: This Mac's, or runner-1's.
                    text={text.atOnce(here.standalone ? here.name : device.this)}
                  />
                </SettingList>
              )}
              {folders}
            </WorkspaceSettings>
          )
        }
        slots={SLOTS}
      />
      <SettingGroup
        title={words.app.settings.computers.phones}
        headingLevel={2}
        {...(here.canPair && phones.devices !== null && phones.devices.length > 0
          ? {
              action: (
                <Button size="small" variant="quiet" onClick={() => setPairing(true)}>
                  {words.app.settings.computers.pairPhone}
                </Button>
              ),
            }
          : {})}
      >
        {!here.canPair ? (
          <p className={s.quiet}>{text.phonesElsewhere}</p>
        ) : phones.devices === null ? null : phones.devices.length === 0 ? (
          <PairPhoneTile onClick={() => setPairing(true)} />
        ) : (
          <PhoneList
            workspace={here.name}
            phones={phones.devices.map((device) => {
              const approval = approvals.of(device.deviceId)
              return { ...phoneOf(device, now, phones.fresh), ...(approval === undefined ? {} : { approval }) }
            })}
            onRemove={phones.remove}
            {...(approvals.actions === undefined ? {} : { approvals: approvals.actions })}
          />
        )}
        {phones.problem !== null && <Problem className={s.failed}>{phones.problem}</Problem>}
        {approvals.problem !== null && <Problem className={s.failed}>{approvals.problem}</Problem>}
      </SettingGroup>
      {pairing && <PhonesDialog workspace={here.name} onClose={() => setPairing(false)} />}
      {removing.failed !== null && <Problem className={s.failed}>{removing.failed}</Problem>}
      {picking.failed !== null && <Problem className={s.failed}>{picking.failed}</Problem>}
      {[...workerAtOnce.failed].map(([workerId, why]) => (
        <Problem key={workerId} className={s.failed}>
          {why}
        </Problem>
      ))}
      {atOnce?.failed === true && <Problem className={s.failed}>{text.failed}</Problem>}
      {/* Asked before the workspace's workers are read, as from the Computers menu: held until they are, to pick the right way to add one. */}
      {adding && workers === null && workersRead.isError && (
        <Problem
          className={s.failed}
          action={
            <>
              <Button size="small" onClick={() => void workersRead.refetch()} disabled={workersRead.isFetching}>
                {text.workersAgain}
              </Button>
              <Button size="small" variant="quiet" onClick={() => setAdding(false)}>
                {text.workersCancel}
              </Button>
            </>
          }
        >
          {text.workersUnread(here.name)}
        </Problem>
      )}
      {adding && workers?.adds === true && here.canManageWorkers && (
        <AddWorkerDialog
          workspace={here.name}
          way={adder.way}
          onWay={adder.setWay}
          ssh={adder.ssh}
          address={adder.address}
          onAddress={adder.setAddress}
          addressError={adder.addressError}
          onAdd={adder.add}
          setup={adder.setup}
          onTrust={adder.trust}
          onAgain={adder.again}
          onStop={adder.stop}
          onCheckWorker={adder.checkWorker}
          onAllow={adder.allow}
          onReach={adder.reach}
          code={adder.code}
          unavailable={adder.unavailable}
          onCheck={adder.check}
          checking={adder.checking}
          onClose={adder.close}
          {...(here.standalone ? {} : { relay: <RelayOfferHere at="worker" /> })}
        />
      )}
      {adding && workers !== null && (workers.adds !== true || !here.canManageWorkers) && (
        <AddWorkerByHandDialog
          workspace={here.name}
          enabled={workers.enabled}
          standalone={here.standalone}
          onClose={() => setAdding(false)}
        />
      )}
    </>
  )
}
