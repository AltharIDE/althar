import { useState } from 'react'

import { BrandMark, Icon, ProjectMark } from '@althar/ui/foundations'
import { Button, LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ALTHAR, FIELD, MERIDIAN, MIN, NOW } from '../../world'
import { EARLIER } from '../day'
import { Card, Drawing, Ground, Node, Steps, type Tone, type Wire } from '../drawn/Drawing'
import { ACTIVE, brandOf, refOf, type Work } from '../drawn/work'
import s from './Tree.module.css'

/*
 * K · Tree: the home drawn as the site draws Althar. Each project is a node, its coordinator, with a wire down to each
 * task at work in it, the task a card: its lead, its steps as a track, where it stands. A wire is cobalt while an
 * agent works down it, violet where the card waits on you, and the call is answered on the card.
 */

const timer = (minutes: number) => `${Math.floor(minutes / 60)}:${String(Math.round(minutes % 60)).padStart(2, '0')}`
const LAST_FIELD = EARLIER[FIELD]![0]!
const weekdayAgo = (days: number) => new Date(NOW - days * 1440 * MIN).toLocaleDateString('en-GB', { weekday: 'long' })

type Publish = 'asks' | 'allowed' | 'denied'

function TaskCard({
  work,
  tone,
  onTask,
  publish,
  onPublish,
  merging,
  onMerge,
}: {
  work: Work
  tone: Tone
  onTask: (threadId: string) => void
  publish: Publish
  onPublish: (to: Publish) => void
  merging: boolean
  onMerge: () => void
}) {
  const { task } = work
  const steps = tone === 'live' ? work.steps.map((one) => (one.state === 'waits' ? { ...one, state: 'now' as const } : one)) : work.steps
  return (
    <Card anchor={`c-${task.id}`} tone={tone} className={s.card}>
      <div className={s.cardTop}>
        <BrandMark brand={brandOf(work.agent)} size={15} />
        <span className={s.idx}>{task.number === undefined ? timer(task.start) : `#${task.number}`}</span>
      </div>
      <button type="button" className={s.title} onClick={() => onTask(task.threadId)}>
        {task.title}
      </button>
      <p className={s.lead}>{work.lead}</p>
      <Steps steps={steps} ready={task.state === 'ready'} className={s.track} />
      {tone === 'call' ? (
        <>
          <p className={s.ask}>
            Asks to run <code className={s.code}>npm publish</code>
          </p>
          <div className={s.acts}>
            <Button size="small" onClick={() => onPublish('denied')}>
              Deny
            </Button>
            <Button size="small" variant="signal" onClick={() => onPublish('allowed')}>
              Allow once
            </Button>
          </div>
        </>
      ) : tone === 'ok' ? (
        <div className={s.status}>
          <span className={s.ok}>
            <Icon name="check" size={14} /> Ready to accept
          </span>
          <Button size="small" variant="signal" onClick={onMerge}>
            Merge
          </Button>
        </div>
      ) : (
        <div className={s.status}>
          <span className={s.doing}>
            {tone === 'live' && <LiveDot />}
            {task.state === 'waiting' ? (publish === 'denied' ? 'Publish denied' : 'Publishing') : merging ? 'Merging' : work.doing}
          </span>
          <span className={s.count}>
            {work.at}/{work.of}
          </span>
        </div>
      )}
    </Card>
  )
}

function Head({ id, line, tone }: { id: string; line: string; tone?: Tone }) {
  const ref = refOf(id)
  return (
    <div className={s.head}>
      <Node anchor={`n-${id}`} size={58}>
        <ProjectMark seed={ref.seed} ink={ref.ink} size={28} />
      </Node>
      <div className={s.label}>
        <span className={s.name}>{ref.name}</span>
        <span className={s.line} data-tone={tone}>
          {line}
        </span>
      </div>
    </div>
  )
}

export function Tree({ props, onTask }: { props: HomeProps; onTask: (threadId: string) => void }) {
  const quiet = (props.needs?.length ?? 0) === 0
  const [publish, setPublish] = useState<Publish>(quiet ? 'allowed' : 'asks')
  const [merging, setMerging] = useState(quiet)
  const althar = ACTIVE(ALTHAR)
  const meridian = ACTIVE(MERIDIAN)
  const toneOf = (work: Work): Tone =>
    work.task.state === 'waiting'
      ? publish === 'asks'
        ? 'call'
        : publish === 'denied'
          ? 'idle'
          : 'live'
      : work.task.state === 'ready'
        ? merging
          ? 'live'
          : 'ok'
        : 'live'
  const wires: Wire[] = [
    ...althar.map((work) => ({ from: `n-${ALTHAR}`, to: `c-${work.task.id}`, tone: toneOf(work) })),
    ...meridian.map((work) => ({ from: `n-${MERIDIAN}`, to: `c-${work.task.id}`, tone: toneOf(work) })),
    { from: `n-${FIELD}`, to: 'c-field-last', tone: 'dim' },
  ]
  const card = (work: Work) => (
    <TaskCard
      key={work.task.id}
      work={work}
      tone={toneOf(work)}
      onTask={onTask}
      publish={publish}
      onPublish={setPublish}
      merging={merging}
      onMerge={() => setMerging(true)}
    />
  )
  const atWork = althar.filter((work) => work.task.state === 'running').length
  return (
    <Ground className={s.page}>
      <Drawing wires={wires} className={s.sheet}>
        <section className={s.band} aria-label="althar">
          <Head
            id={ALTHAR}
            line={merging ? `Merging #1497; ${atWork} at work` : `#1497 ready to accept; ${atWork} at work`}
            tone={merging ? undefined : 'ok'}
          />
          <div className={s.fan}>{althar.map(card)}</div>
        </section>
        <div className={s.pair}>
          <section className={s.band} aria-label="meridian">
            <Head
              id={MERIDIAN}
              line={
                publish === 'asks' ? 'Waits on you to publish SDK 2.3' : publish === 'allowed' ? 'Publishing SDK 2.3' : 'Fixing the refunds'
              }
              tone={publish === 'asks' ? 'call' : undefined}
            />
            <div className={s.fan}>{meridian.map(card)}</div>
          </section>
          <section className={s.band} aria-label="field-notes">
            <Head id={FIELD} line={`Quiet since ${weekdayAgo(LAST_FIELD.days)}`} />
            <div className={s.fan}>
              <Card anchor="c-field-last" tone="dim" className={s.card}>
                <div className={s.cardTop}>
                  <Icon name="check" size={15} />
                  <span className={s.idx}>#88</span>
                </div>
                <span className={s.title}>{LAST_FIELD.title}</span>
                <p className={s.lead}>Merged {weekdayAgo(LAST_FIELD.days)}</p>
              </Card>
            </div>
          </section>
        </div>
      </Drawing>
    </Ground>
  )
}
