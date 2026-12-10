import { type CSSProperties, useState } from 'react'

import { BrandMark, Icon, ProjectMark } from '@althar/ui/foundations'
import { Button, LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ALTHAR, MERIDIAN, MIN, NOW } from '../../world'
import { chatStore, KEEP_DAYS, useChats } from '../chats/engine'
import { clockOf, LOOKED } from '../day'
import { Card, Ground, Node, Steps } from '../drawn/Drawing'
import { ACTIVE, brandOf, MERGED, refOf } from '../drawn/work'
import { ChatComposer } from '../Frame'
import s from './Bento.module.css'

/*
 * N · Bento: the home as a few tiles of different sizes, each one thing drawn as the site draws it. What waits on you
 * takes the tall tile and is answered there; what's at work is its lanes, each with its point of light; the evening
 * ahead is a stretch of the ruler; what merged today, with what each changed; and a line to ask this Mac on.
 */

const FROM = (() => {
  const at = new Date(NOW - LOOKED * MIN)
  return at.getHours() * 60 + at.getMinutes()
})()
const minutesOf = (minutesAgo: number) => {
  const at = new Date(NOW - minutesAgo * MIN)
  return at.getHours() * 60 + at.getMinutes()
}
/** The ruler of the evening tile: from when you looked to two hours past now. */
const TO = minutesOf(-120)
const along = (minutesAgo: number) => `${(((minutesOf(minutesAgo) - FROM) / (TO - FROM)) * 100).toFixed(2)}%`

/** What each merge changed, lines in and out. */
const DIFFS: Readonly<Record<number, readonly [number, number]>> = { 1489: [218, 40], 1496: [36, 12], 212: [154, 61] }

type Publish = 'asks' | 'allowed' | 'denied'

function Calls({
  publish,
  onPublish,
  merging,
  onMerge,
}: {
  publish: Publish
  onPublish: (to: Publish) => void
  merging: boolean
  onMerge: () => void
}) {
  const meridian = refOf(MERIDIAN)
  const althar = refOf(ALTHAR)
  if (publish !== 'asks' && merging)
    return (
      <Card tone="idle" className={`${s.tile} ${s.calls} ${s.rest}`}>
        <Node anchor="rest" size={54}>
          <Icon name="check" size={20} />
        </Node>
        <h3 className={s.restTitle}>Nothing needs you</h3>
        <p className={s.restLine}>A call an agent waits on comes here, to answer in place.</p>
      </Card>
    )
  return (
    <Card tone={publish === 'asks' ? 'call' : 'ok'} className={`${s.tile} ${s.calls}`}>
      <h3 className={s.tileHead}>Waits on you</h3>
      {publish === 'asks' ? (
        <div className={s.call}>
          <span className={s.from}>
            <ProjectMark seed={meridian.seed} ink={meridian.ink} size={16} /> meridian
            <span className={s.fromTask}>Release the SDK 2.3</span>
          </span>
          <p className={s.callTitle}>Publish SDK 2.3 to npm</p>
          <code className={s.command}>
            <span className={s.prompt}>$</span> npm publish --access public
          </code>
          <div className={s.acts}>
            <Button size="small" onClick={() => onPublish('denied')}>
              Deny
            </Button>
            <Button size="small" variant="signal" onClick={() => onPublish('allowed')}>
              Allow once
            </Button>
          </div>
        </div>
      ) : (
        <p className={s.said}>
          <Icon name="check" size={14} /> {publish === 'allowed' ? 'Publishing SDK 2.3' : 'Publish denied'}
        </p>
      )}
      <div className={s.ready}>
        <span className={s.from}>
          <ProjectMark seed={althar.seed} ink={althar.ink} size={16} /> althar
          <span className={s.fromTask}>#1497</span>
        </span>
        <p className={s.readyTitle}>The load popover shows workers at a glance</p>
        <Steps steps={[1, 2, 3, 4].map((i) => ({ name: `Step ${i}`, state: 'done' as const }))} ready className={s.readySteps} />
        <div className={s.readyRow}>
          <span className={s.ok}>
            <Icon name="check" size={14} /> All 7 checks passed
          </span>
          {merging ? (
            <span className={s.live}>
              <LiveDot /> Merging
            </span>
          ) : (
            <Button size="small" variant="signal" onClick={onMerge}>
              Merge
            </Button>
          )}
        </div>
      </div>
    </Card>
  )
}

function AtWork({ onTask }: { onTask: (threadId: string) => void }) {
  const works = [...ACTIVE(ALTHAR), ...ACTIVE(MERIDIAN)].filter((work) => work.task.state === 'running')
  return (
    <Card tone="live" className={`${s.tile} ${s.work}`}>
      <h3 className={s.tileHead}>At work</h3>
      <ul className={s.lanes}>
        {works.map((work) => {
          const ref = refOf(work.task.project)
          return (
            <li key={work.task.id} className={s.lane}>
              <ProjectMark seed={ref.seed} ink={ref.ink} size={16} />
              <button type="button" className={s.laneTitle} onClick={() => onTask(work.task.threadId)}>
                {work.task.title}
              </button>
              <Steps steps={work.steps} className={s.laneSteps} />
              <span className={s.laneDoing}>
                <BrandMark brand={brandOf(work.agent)} size={13} />
                {work.doing.replace(' what review found', '')}
              </span>
            </li>
          )
        })}
      </ul>
    </Card>
  )
}

function Evening({ asking }: { asking: boolean }) {
  const marks = [
    { at: 52, what: 'Review passed', tone: 'ok' },
    { at: 38, what: '#1497 opened', tone: 'ok' },
    { at: 9, what: asking ? 'Asks to publish' : 'Publishing', tone: asking ? 'call' : 'live' },
  ] as const
  return (
    <Card className={`${s.tile} ${s.evening}`}>
      <h3 className={s.tileHead}>This evening</h3>
      <div className={s.mini}>
        <span className={s.miniLine} />
        {Array.from({ length: Math.floor((TO - FROM) / 30) + 1 }, (_, i) => {
          const minutes = Math.ceil(FROM / 30) * 30 + i * 30
          if (minutes > TO) return null
          const left = `${(((minutes - FROM) / (TO - FROM)) * 100).toFixed(2)}%`
          return (
            <span key={minutes} className={s.miniTick} data-hour={minutes % 60 === 0 || undefined} style={{ left } as CSSProperties}>
              {minutes % 60 === 0 && <span className={s.miniHour}>{String(minutes / 60).padStart(2, '0')}:00</span>}
            </span>
          )
        })}
        {marks.map((mark) => (
          <span
            key={mark.at}
            className={s.miniMark}
            data-tone={mark.tone}
            style={{ left: along(mark.at) }}
            title={`${clockOf(mark.at)} ${mark.what}`}
          />
        ))}
        <span className={s.miniNow} style={{ left: along(0) }}>
          {clockOf(0)}
        </span>
        <span className={s.miniAhead} style={{ left: along(-36) }} />
      </div>
      <ul className={s.next}>
        <li>
          <span className={s.nextAt}>{clockOf(-36)}</span> Nightly dependency check
        </li>
        <li>
          <span className={s.nextAt}>Then</span> Release notes for 0.11, once #1497 merges
        </li>
      </ul>
    </Card>
  )
}

function Merged({ onTask }: { onTask: (threadId: string) => void }) {
  return (
    <Card className={`${s.tile} ${s.merged}`}>
      <h3 className={s.tileHead}>Merged today</h3>
      <ul className={s.mergedList}>
        {MERGED.map((task) => {
          const ref = refOf(task.project)
          const [added, removed] = DIFFS[task.number!] ?? [0, 0]
          return (
            <li key={task.id}>
              <button type="button" className={s.mergedRow} onClick={() => onTask(task.threadId)}>
                <ProjectMark seed={ref.seed} ink={ref.ink} size={16} />
                <span className={s.mergedTitle}>{task.title}</span>
                <span className={s.diff}>
                  <span className={s.added}>+{added}</span> <span className={s.removed}>−{removed}</span>
                </span>
              </button>
            </li>
          )
        })}
      </ul>
    </Card>
  )
}

function AskTile() {
  useChats()
  const chats = chatStore.open().slice(0, 2)
  const [asked, setAsked] = useState<string | null>(null)
  return (
    <Card className={`${s.tile} ${s.ask}`}>
      <h3 className={s.tileHead}>This Mac</h3>
      <ChatComposer className={s.askBox} placeholder="Ask about this Mac" onSend={(text) => setAsked(chatStore.start(text).title)} />
      <ul className={s.chats}>
        {asked !== null && (
          <li className={s.chatRow}>
            <LiveDot /> <span className={s.chatTitle}>{asked}</span>
          </li>
        )}
        {chats
          .filter((one) => one.title !== asked)
          .map((one) => {
            const days = Math.max(1, Math.ceil(KEEP_DAYS - (Date.now() - new Date(one.latestAt).getTime()) / 86_400_000))
            return (
              <li key={one.threadId} className={s.chatRow}>
                <span className={s.chatTitle}>{one.title}</span>
                <span className={s.chatLeft}>{days} d</span>
              </li>
            )
          })}
      </ul>
    </Card>
  )
}

export function Bento({ props, onTask }: { props: HomeProps; onTask: (threadId: string) => void }) {
  const quiet = (props.needs?.length ?? 0) === 0
  const [publish, setPublish] = useState<Publish>(quiet ? 'allowed' : 'asks')
  const [merging, setMerging] = useState(quiet)
  return (
    <Ground className={s.page}>
      <div className={s.grid}>
        <Calls publish={publish} onPublish={setPublish} merging={merging} onMerge={() => setMerging(true)} />
        <AtWork onTask={onTask} />
        <Evening asking={publish === 'asks'} />
        <AskTile />
        <Merged onTask={onTask} />
      </div>
    </Ground>
  )
}
