import { type ReactNode, useState } from 'react'

import { Icon, type IconName } from '@althar/ui/foundations'
import { Disclosure, DisclosureTrigger, Fold, LinkButton, Problem } from '@althar/ui/primitives'
import { FailedLogs, logLines, NoteDetails } from '@althar/ui/thread'

import { Rhythm } from '../../../../packages/ui/src/lib/dom/rhythm'
import { linkedWords } from '../../src/renderer/shared/thread/noteLinks'
import type { Group, Held } from './group'
import s from './Lines.module.css'
import { cameOf, clock, type Ev, type Kind, nowOf, spanOf, type Story, type Words } from './story'

/*
 * A group's line, drawn one way wherever it stands: words in the thread's
 * quiet grey, at the message's own left edge, with a chevron after them. No
 * icon, no name, no rule. What goes on now has a light passing over it, as
 * the turn's own line has. It opens, on the kit's Fold, to what it stands for.
 */

/** What is happening, with the light the app passes over work under way. */
const Going = ({ children }: { children: string }) => (
  <span className={s.going}>
    {children}
    <span className={s.sheen} data-words={children} aria-hidden="true" />
  </span>
)

const Said = ({ words }: { words: Words }) => (
  <>
    {words.past !== '' && <span className={s.past}>{words.past}</span>}
    {words.past !== '' && words.now !== null && <span aria-hidden="true">·</span>}
    {words.now !== null && <Going key={words.now}>{words.now}</Going>}
  </>
)
const whole = (words: Words) => [words.past, words.now].filter((one) => one !== null && one !== '').join(' · ')

const Chevron = () => <Icon name="chevron" size={10} className={s.chevron} />

/** A line that opens to what is under it. */
function Opens({ words, children, className }: { words: Words; children: ReactNode; className?: string | undefined }) {
  return (
    <Disclosure rhythm={Rhythm.Line} className={`${s.opens} ${className ?? ''}`}>
      <DisclosureTrigger>
        <button type="button" className={s.head} title={whole(words)}>
          <Said words={words} />
          <Chevron />
        </button>
      </DisclosureTrigger>
      <Fold bleed={false}>{children}</Fold>
    </Disclosure>
  )
}

/** What an event was, whole: the sentence the runtime wrote, its logs, its raw answer, and Undo for a setting. */
function Whole({ event }: { event: Ev }) {
  const [undone, setUndone] = useState(false)
  return (
    <>
      <p className={s.full}>
        {linkedWords(event.full, event.links)}
        {event.undo === true && (
          <>
            {' '}
            <LinkButton disabled={undone} onClick={() => setUndone(true)}>
              {undone ? 'Undone' : 'Undo'}
            </LinkButton>
          </>
        )}
      </p>
      {event.logs !== undefined && (
        <FailedLogs
          logs={event.logs.map((log) => ({
            name: log.name,
            url: log.url,
            lines: log.log === null ? null : logLines(log.log),
            missing: log.missing,
          }))}
        />
      )}
      {event.details !== undefined && <NoteDetails>{event.details}</NoteDetails>}
    </>
  )
}

/** A story's steps, in order, each with when it was and what it said. */
const Steps = ({ events }: { events: ReadonlyArray<Ev> }) => (
  <ol className={s.steps}>
    {events.map((event) => (
      <li key={event.id}>
        <time>{clock(event.at)}</time>
        <div>
          <Whole event={event} />
        </div>
      </li>
    ))}
  </ol>
)

/** A row of an opened list: a few words and when, opening to the whole of it. */
function Row({ words, when, children }: { words: ReactNode; when: string; children: ReactNode }) {
  return (
    <li>
      <Disclosure>
        <DisclosureTrigger>
          <button type="button" className={s.row}>
            <span className={s.rowWords}>{words}</span>
            <Chevron />
            <span className={s.when}>{when}</span>
          </button>
        </DisclosureTrigger>
        <Fold bleed={false}>
          <div className={s.rowBody}>{children}</div>
        </Fold>
      </Disclosure>
    </li>
  )
}

/** An event's row names what it was about, where others of the list are about something else. */
const named = (event: Ev) => {
  const number = event.kind === 'merge' ? event.on : ''
  return number === '' ? event.row : `${event.row} · ${number}`
}
const EventRows = ({ events }: { events: ReadonlyArray<Ev> }) => (
  <ul className={s.list}>
    {events.map((event) => (
      <Row key={event.id} words={named(event)} when={clock(event.at)}>
        <Whole event={event} />
      </Row>
    ))}
  </ul>
)

/** A story's own words: what it is doing, or what came of it. */
const wordsOf = (story: Story) => nowOf(story) ?? cameOf(story)
const whenOf = (story: Story) =>
  story.kind === 'merge' && story.events.length > 1 && story.stands === 'over'
    ? `${clock(story.to)}, after ${spanOf(story.to - story.from)}`
    : clock(story.to)
const StoryRows = ({ stories }: { stories: ReadonlyArray<Story> }) => (
  <ul className={s.list}>
    {stories.map((story) => (
      <Row key={story.id} words={story.stands === 'going' ? <Going>{wordsOf(story)}</Going> : wordsOf(story)} when={whenOf(story)}>
        <Steps events={story.events} />
      </Row>
    ))}
  </ul>
)

/**
 * What hasn't recovered: said in the open as the app says any problem, with
 * its ways on beside it, and what led to it behind the chevron.
 */
export function Trouble({ story, className }: { story: Story; className?: string | undefined }) {
  const last = story.events.at(-1)
  const [pressed, setPressed] = useState<string | null>(null)
  if (last === undefined) return null
  return (
    <Disclosure rhythm={Rhythm.Line} className={`${s.trouble} ${className ?? ''}`}>
      <div className={s.troubleHead}>
        <Problem
          as="div"
          action={
            <span className={s.ways}>
              {last.ways?.map((way) => (
                <LinkButton key={way.label} disabled={pressed !== null} onClick={() => setPressed(way.label)}>
                  {way.label}
                </LinkButton>
              ))}
            </span>
          }
        >
          {linkedWords(last.trouble ?? last.row, last.links)}
        </Problem>
        <DisclosureTrigger>
          <button type="button" className={s.more} aria-label="What led to it">
            <Chevron />
          </button>
        </DisclosureTrigger>
      </div>
      <Fold bleed={false}>
        <div className={s.told}>
          <Steps events={story.events} />
        </div>
      </Fold>
    </Disclosure>
  )
}

export function GroupLine({ group }: { group: Group }) {
  const { form, words, events, stories } = group
  const only = stories.length === 1 ? stories[0] : undefined
  const after = group.after === true ? s.after : undefined
  switch (form) {
    case 'trouble':
      return only === undefined ? null : <Trouble story={only} className={after} />
    case 'outcome':
      return (
        <p className={`${s.outcome} ${after ?? ''}`} data-rhythm={Rhythm.Line}>
          {linkedWords(
            words.past,
            stories.flatMap((story) => story.events.at(-1)?.links?.filter((link) => words.past.includes(link.label)) ?? []),
          )}
        </p>
      )
    case 'story':
      return (
        <Opens words={words} className={after}>
          <div className={s.told}>
            <Steps events={only?.events ?? []} />
          </div>
        </Opens>
      )
    case 'line':
    case 'under': {
      // One thing alone opens to itself, not to a list of one.
      if (events !== null)
        return (
          <Opens words={words} className={after}>
            {events.length === 1 ? (
              <div className={s.told}>
                <Whole event={events[0]!} />
              </div>
            ) : (
              <EventRows events={events} />
            )}
          </Opens>
        )
      return (
        <Opens words={words} className={after}>
          {only === undefined ? (
            <StoryRows stories={stories} />
          ) : (
            <div className={s.told}>
              <Steps events={only.events} />
            </div>
          )}
        </Opens>
      )
    }
  }
}

const GLYPH: Readonly<Record<Kind, IconName>> = {
  connection: 'offline',
  compaction: 'compress',
  merge: 'pr',
  release: 'commit',
  checks: 'check',
  conflict: 'conflict',
  ship: 'commit',
  setting: 'gear',
}

/** What happened while a turn ran, in its work: a row for each story, beside its tool calls and as quiet. */
export const InWork = ({ held }: { held: Held }) =>
  held.stories.map((story) => (
    <Disclosure key={story.id} className={s.inWork}>
      <DisclosureTrigger>
        <button type="button" className={s.step}>
          <Icon name={GLYPH[story.kind]} size={12} />
          <span className={s.rowWords}>
            {story.stands === 'going' && story.kind === 'merge'
              ? story.events.at(-1)?.row.concat(` · ${story.events.at(-1)?.on}`)
              : wordsOf(story)}
          </span>
          <Chevron />
        </button>
      </DisclosureTrigger>
      <Fold bleed={false}>
        <div className={s.stepBody}>
          <Steps events={story.events} />
        </div>
      </Fold>
    </Disclosure>
  ))
