import { type ReactNode, useState } from 'react'

import { HalftoneMark, ProjectMark } from '@althar/ui/foundations'
import { Button, LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ALTHAR, FIELD, MERIDIAN, NOW } from '../../world'
import { clockOf, DAY, LOOKED } from '../day'
import { ROOM, RUNS } from '../extra'
import { PROJECT_REFS } from '../projects'
import { Halftone } from './Halftone'
import s from './FrontPage.module.css'

/*
 * H · Front page: the home as the evening's paper, written for you by your coordinators from what happened since you
 * looked. What needs you is the lead, its call answered in the story; what's ready to merge stands beside it with
 * the picture its task handed in, printed in halftone as Althar's mark is. Under the fold a column per project: what
 * its agents are at, in a headline and a line, and what merged. In the margin, this Mac and what's due tonight.
 */

const PICTURES = {
  workers: new URL('./workers.png', import.meta.url).href,
  chrome: new URL('./chrome.png', import.meta.url).href,
}

const today = new Date(NOW)
const DATE = today.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })
const part = today.getHours() < 12 ? 'Morning' : today.getHours() < 18 ? 'Afternoon' : 'Evening'

const refOf = (id: string) => PROJECT_REFS.find((one) => one.seed === id)!
const taskOf = (slug: string) => DAY.find((one) => one.id === `t_${slug}`)!

function Kicker({ project, children, call }: { project: string; children: ReactNode; call?: boolean }) {
  const ref = refOf(project)
  return (
    <span className={s.kicker} data-call={call || undefined}>
      <ProjectMark seed={ref.seed} ink={ref.ink} size={14} />
      {ref.name}
      <span className={s.kickerRule} />
      {children}
    </span>
  )
}

/** A story under the fold: its headline, its line, and what's at it now. */
function Story({
  headline,
  children,
  at,
  picture,
  onOpen,
}: {
  headline: string
  children: ReactNode
  at?: ReactNode
  picture?: ReactNode
  onOpen?: () => void
}) {
  return (
    <article className={s.story}>
      {picture}
      <h3 className={s.storyHead}>
        <button type="button" onClick={onOpen}>
          {headline}
        </button>
      </h3>
      <p className={s.storyText}>{children}</p>
      {at !== undefined && <p className={s.byline}>{at}</p>}
    </article>
  )
}

/** What else happened since you looked, in a line each: what merged, and what your rules answered. */
function Brief() {
  const merged = DAY.filter((one) => one.state === 'merged').sort((a, b) => (a.end ?? 0) - (b.end ?? 0))
  return (
    <section className={s.brief}>
      <h3 className={s.briefHead}>In brief</h3>
      <ul>
        {merged.map((one) => (
          <li key={one.id}>
            <span className={s.time}>{clockOf(one.end!)}</span>
            <span>
              Merged <span className={s.number}>#{one.number}</span> {one.title}
              <span className={s.whose}>, {refOf(one.project).name}</span>
            </span>
          </li>
        ))}
        <li>
          <span className={s.time}>All day</span>
          <span>Your rules answered 14 asks while you were away.</span>
        </li>
      </ul>
    </section>
  )
}

export function FrontPage({ props, onTask }: { props: HomeProps; onTask: (threadId: string) => void }) {
  const [publish, setPublish] = useState<'asks' | 'allowed' | 'denied'>('asks')
  const [merge, setMerge] = useState(false)
  const [started, setStarted] = useState(false)
  const quiet = (props.needs?.length ?? 0) === 0
  const open = (slug: string) => () => onTask(`th_${slug}`)
  const free = ROOM.free

  const lead = quiet ? (
    <section className={s.lead}>
      <span className={s.kicker}>Tonight</span>
      <h2 className={s.leadHead}>Nothing needs you this evening</h2>
      <p className={s.standfirst}>
        Four agents are at work in althar and meridian. The next thing due is althar’s nightly dependency check, at {clockOf(-36)}.
      </p>
      <Brief />
    </section>
  ) : (
    <section className={s.lead}>
      <Kicker project={MERIDIAN} call>
        Needs you
      </Kicker>
      <h2 className={s.leadHead}>
        <button type="button" onClick={open('sdk-release')}>
          SDK 2.3 is one command from release
        </button>
      </h2>
      <p className={s.standfirst}>
        The changelog is written and the build passed. Publishing always asks first, so the release waits on your word.
      </p>
      <div className={s.ask} data-said={publish}>
        <span className={s.askKind}>Permission</span>
        <code className={s.askCommand}>
          <span className={s.prompt}>$</span> npm publish --access public
        </code>
        <span className={s.askActs}>
          {publish === 'asks' ? (
            <>
              <Button size="small" onClick={() => setPublish('denied')}>
                Deny
              </Button>
              <Button size="small" variant="signal" onClick={() => setPublish('allowed')}>
                Allow once
              </Button>
            </>
          ) : publish === 'allowed' ? (
            <span className={s.answered}>
              <LiveDot /> Publishing
            </span>
          ) : (
            <span className={s.answered}>Denied. The release stops here.</span>
          )}
        </span>
      </div>
      <p className={s.byline}>Release the SDK 2.3, waiting since {clockOf(9)}</p>
      <Brief />
    </section>
  )

  const second = quiet ? (
    <section className={s.second}>
      <Halftone src={PICTURES.workers} ratio={600 / 470} label="This Mac’s load, with its agents" />
      <p className={s.caption}>This Mac’s load tonight: two of four agents at work.</p>
      <Kicker project={ALTHAR}>In review</Kicker>
      <h2 className={s.secondHead}>
        <button type="button" onClick={open('worker-fetches')}>
          A worker now fetches and pushes its own code
        </button>
      </h2>
      <p className={s.storyText}>Implemented by Opus 5.5 since the afternoon; GPT-6.2 Sol reviews it on studio now.</p>
    </section>
  ) : (
    <section className={s.second}>
      <Halftone src={PICTURES.workers} ratio={600 / 470} label="The load popover, from the task’s evidence" />
      <p className={s.caption}>The load popover, from the task’s evidence: what each agent takes of This Mac.</p>
      <Kicker project={ALTHAR} call>
        Ready to merge
      </Kicker>
      <h2 className={s.secondHead}>
        <button type="button" onClick={open('load-popover')}>
          Workers at a glance
        </button>
      </h2>
      <p className={s.storyText}>
        <span className={s.number}>#1497</span>, all 7 checks passed, +412 −96. Codex’s review found nothing to fix.
      </p>
      <span className={s.secondActs}>
        {merge ? (
          <span className={s.answered}>
            <LiveDot /> Merging #1497
          </span>
        ) : (
          <Button size="small" variant="signal" onClick={() => setMerge(true)}>
            Accept and merge
          </Button>
        )}
      </span>
    </section>
  )

  const althar = (
    <div className={s.column}>
      <ColumnHead project={ALTHAR} />
      <Story
        headline="A worker fetches, reviews and pushes its own code"
        onOpen={open('worker-fetches')}
        at={
          <>
            <LiveDot /> In review on studio
          </>
        }
      >
        Opus 5.5 finished implementing at {clockOf(95)}; GPT-6.2 Sol has been reviewing it since.
      </Story>
      <Story
        headline="Compaction lines learn their token counts"
        onOpen={open('compaction-tokens')}
        at={
          <>
            <LiveDot /> Implementing
          </>
        }
      >
        Moved to Codex at {clockOf(160)}, when Claude Code reached its limit, and carried on.
      </Story>
      <Story
        headline="The window’s chrome, prototyped"
        onOpen={open('window-chrome')}
        picture={<Halftone src={PICTURES.chrome} ratio={900 / 400} label="The window’s bar, from the prototype" />}
        at={
          <>
            <LiveDot /> Prototyping, on <span className={s.address}>localhost:6196</span>
          </>
        }
      >
        Directions for the window’s bar, the coordinator’s bar and Settings, on a lab page you can click through.
      </Story>
    </div>
  )

  const meridian = (
    <div className={s.column}>
      <ColumnHead project={MERIDIAN} />
      <Story
        headline="Refunds go through the rate limiter"
        onOpen={open('refund-limiter')}
        at={
          <>
            <LiveDot /> Fixing what review found
          </>
        }
      >
        Review found two things at {clockOf(taskOf('refund-limiter').steps[1]!.to!)}: a retry that skips the limiter, and a missing test.
        Opus 5.5 is on both.
      </Story>
    </div>
  )

  const field = (
    <div className={s.column}>
      <ColumnHead project={FIELD} />
      <article className={s.story}>
        <h3 className={s.storyHead}>Quiet since Saturday</h3>
        <p className={s.storyText}>Kept for later, when you want it: moving the notes site to Astro 6.</p>
        <p className={s.byline}>
          {started ? (
            <>
              <LiveDot /> Started
            </>
          ) : (
            <Button size="small" icon="play" onClick={() => setStarted(true)}>
              Start it
            </Button>
          )}
        </p>
      </article>
    </div>
  )

  return (
    <div className={s.page}>
      <div className={s.sheet}>
        <header className={s.masthead}>
          <div className={s.dateline}>
            <span>{DATE}</span>
            <span>Since you looked at {clockOf(LOOKED)}</span>
            <span>
              {part} edition, {clockOf(0)}
            </span>
          </div>
          <div className={s.flag}>
            <HalftoneMark size={58} rise={false} />
            <h1 className={s.flagWord}>The Day’s Work</h1>
          </div>
          <div className={s.rules} />
        </header>

        <div className={s.above}>
          {lead}
          {second}
        </div>

        <div className={s.below}>
          {althar}
          {meridian}
          {field}
          <aside className={s.margin}>
            <section className={s.box}>
              <h3 className={s.boxHead}>This Mac</h3>
              <p className={s.room}>
                <span className={s.big}>{free}</span> GB free of {ROOM.size} GB
              </p>
              <div className={s.disk}>
                <span style={{ width: `${((ROOM.size - free) / ROOM.size) * 100}%` }} />
              </div>
              <ul className={s.runs}>
                {RUNS.map((run) => (
                  <li key={run.id}>
                    <span className={s.runName}>{run.name}</span>
                    <span className={s.address}>{run.address.replace('localhost', '')}</span>
                  </li>
                ))}
              </ul>
            </section>
            <section className={s.box}>
              <h3 className={s.boxHead}>Tonight</h3>
              <ul className={s.listings}>
                <li>
                  <span className={s.time}>{clockOf(-36)}</span>
                  <span>
                    Nightly dependency check <span className={s.whose}>althar</span>
                  </span>
                </li>
                <li>
                  <span className={s.time}>Then</span>
                  <span>
                    Release notes for 0.11, once #1497 merges <span className={s.whose}>althar</span>
                  </span>
                </li>
              </ul>
            </section>
          </aside>
        </div>
      </div>
    </div>
  )
}

function ColumnHead({ project }: { project: string }) {
  const ref = refOf(project)
  return (
    <h2 className={s.columnHead} style={{ color: `var(--project-${ref.ink})` }}>
      <ProjectMark seed={ref.seed} ink={ref.ink} size={16} />
      {ref.name}
    </h2>
  )
}
