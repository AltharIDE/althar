import { ProjectTabs } from '@althar/ui/chrome'
import { ModelPick } from '@althar/ui/composer'
import { TaskLaunch, type TaskLaunchProps, type LaunchStep } from '@althar/ui/coordinator'
import { EdgeSheet, Island, type IslandSaying } from '@althar/ui/home'
import { type ModelInfo } from '@althar/ui/primitives'
import { type ReactNode } from 'react'

import s from './app.module.css'
import { EDGE_NEEDS, EDGE_WORK, edgeLineOf, FROM_231, MARKED, NOTCH, PLAN_432, PROJECT } from './world'

/*
 * The app, as the pictures show it: whole windows and single pieces, drawn
 * by @althar/ui's own components with the kit's demo world (Tally, a
 * payments API, and task 432, the refunds backfill from Linear's TAL-231),
 * touched up where a picture wants it.
 */

const none = () => {}

/* ---- the bar every window shares: the tabs, with the system's lights drawn, and the screen's own controls at its end ---- */

const TABS = MARKED.map((p) => ({ id: p.id, name: p.name, seed: p.id, ink: p.ink, running: p.running, yours: p.yours ? 1 : 0 }))

export function Tabs({ current, only = false, end }: { current: string | null; only?: boolean; end?: ReactNode }) {
  const tabs = only ? TABS.filter((tab) => tab.id === current) : TABS.slice(0, 3)
  return <ProjectTabs tabs={tabs} current={current} onSelect={none} onClose={none} yours={3} lights="drawn" end={end} />
}

/* ---- the lead's plan for task 432: its team, step by step ---- */

export function Launch({
  steps,
  wait = 30,
  task = '432',
  title = 'Backfill idempotency keys on refunds created before PR 1184',
  from = true,
  estimate,
  narrow = false,
  ...more
}: {
  steps?: readonly LaunchStep[]
  wait?: number
  task?: string
  title?: string
  from?: boolean
  estimate?: string
  /** Laid out for a narrow window: each step's agents under its name, the estimate shorter. */
  narrow?: boolean
} & Partial<Pick<TaskLaunchProps, 'drafting' | 'startsAt' | 'queued' | 'preset'>>) {
  const plan = steps ?? PLAN_432
  estimate ??= narrow ? 'About 40 min · about $2' : 'About 40 min · about $2 on your subscriptions'
  const launch = (
    <TaskLaunch
      task={task}
      title={title}
      {...(from ? { from: FROM_231 } : {})}
      project={PROJECT}
      estimate={estimate}
      steps={plan}
      picker={({ agent, owner, onOpenChange }) => (
        <ModelPick
          variant="field"
          placement="below"
          owner={owner}
          model={agent}
          pinned={[]}
          effort="High"
          defaultEffort="High"
          onChange={none}
          onEffort={none}
          onOpenChange={onOpenChange}
        />
      )}
      wait={wait}
      onStart={none}
      {...more}
    />
  )
  return narrow ? <div className={s.narrowPlan}>{launch}</div> : launch
}

/* ---- the island, round the notch, and what drops from it ---- */

export function IslandOpen({
  open = true,
  saying,
  waiting = EDGE_NEEDS.length,
}: {
  open?: boolean
  saying?: IslandSaying
  waiting?: number
}) {
  return (
    <Island notch={NOTCH} waiting={waiting} open={open} onOpenChange={none} onOpenApp={none} saying={saying ?? null}>
      <EdgeSheet
        tone="ink"
        waiting={EDGE_NEEDS.length}
        needs={EDGE_NEEDS.map((call) => edgeLineOf(call, none))}
        work={EDGE_WORK}
        onOpenApp={none}
      />
    </Island>
  )
}
