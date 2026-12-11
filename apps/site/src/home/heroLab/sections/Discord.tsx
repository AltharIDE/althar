import { Logo } from '@althar/ui/foundations'
import { useRef } from 'react'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { DiscordMark } from '../../../shared/Bar'
import { useMarks } from '../../bodies/kit/loop'
import { useGlide } from '../../bodies/kit/Typing'
import { KM } from '../../story/Altitude'
import { COMMUNITY } from '../../story/scenes'
import st from '../../story/Story.module.css'
import x from './Discord.module.css'

/*
 * PROTOTYPE (heroLab): the community, three ways, all on the page's paper,
 * the lab's bar picking one (A to C). A, Conversation: #general alone, a
 * message landing at a time, as one calm card. B, Answers: three questions
 * people ask, each with the team's answer. C, Rooms: the channels, each
 * with what it's for, office hours to book at the foot. The people asking
 * are invented, as the demo projects are; what they're told is true
 * (story/scenes.tsx COMMUNITY).
 */

export type DiscordTake = 'a' | 'b' | 'c'

const TEAM = new Set(COMMUNITY.team)
const LEAD = 'Ask how anything works, hear what’s next first, and tell the people who build Althar what you need.'

const initials = (name: string) =>
  name
    .split(/[\s._-]+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0]!.toUpperCase())
    .join('')

function Avatar({ who, hue }: { who: string; hue?: string }) {
  return TEAM.has(who) ? (
    <span className={cx(x.avatar, x.team)}>
      <Logo size={15} />
    </span>
  ) : (
    <span className={x.avatar} style={{ background: hue }}>
      {initials(who)}
    </span>
  )
}

function Byline({ who, at }: { who: string; at?: string }) {
  return (
    <p className={x.byline}>
      <b>{who}</b>
      {TEAM.has(who) && <span className={x.tag}>Team</span>}
      {at && <time>{at}</time>}
    </p>
  )
}

/** `book`: office hours too, where the take doesn't offer them already. */
function Ways({ book }: { book: boolean }) {
  return (
    <div className={x.ways}>
      <a className={x.join} href={LINKS.discord}>
        <DiscordMark size={18} />
        Join on Discord
      </a>
      {book && (
        <a className={x.book} href={LINKS.officeHours}>
          Book office hours
        </a>
      )}
    </div>
  )
}

function Words({ centred }: { centred?: boolean }) {
  return (
    <div className={cx(x.words, centred && x.centred)}>
      <h2 id="community-h" className={cx(st.title, st.quiet)}>
        Built in the open. <b>Built with you.</b>
      </h2>
      <p className={x.lead}>{LEAD}</p>
      <Ways book={Boolean(centred)} />
    </div>
  )
}

/* ---- A: the conversation ---- */

const EVERY = 2300
const FIRST = 4
const AT = COMMUNITY.chat.map((_, i) => (i < FIRST ? 0 : (i - FIRST + 1) * EVERY))
const TYPING = 1300
const LENGTH = AT.at(-1)! + 3200
const MARKS = [...AT, ...AT.map((at) => Math.max(0, at - TYPING))]

function Conversation() {
  const box = useRef<HTMLDivElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const [ms] = useMarks(box, LENGTH, LENGTH, MARKS)
  useGlide(list)
  const shown = AT.filter((at) => ms >= at).length
  const next = COMMUNITY.chat[shown]
  const typing = next && ms >= AT[shown]! - TYPING ? next.who : null
  return (
    <>
      <Words centred />
      <div ref={box} className={x.chat} role="img" aria-label={COMMUNITY.label}>
        <header className={x.chatTop}>
          <span className={x.hash}>#</span>
          <b>general</b>
          <span>{COMMUNITY.topic}</span>
        </header>
        <div className={x.room}>
          <div ref={list} className={x.list}>
            {COMMUNITY.chat.slice(0, shown).map((m, i) => (
              <article key={i} className={cx(x.message, i >= FIRST && x.lands)}>
                <Avatar who={m.who} hue={m.hue} />
                <div>
                  <Byline who={m.who} at={m.at.replace('Today at ', '')} />
                  <p className={x.text}>{m.text}</p>
                  {m.reactions && (
                    <p className={x.reactions}>
                      {m.reactions.map(([emoji, n]) => (
                        <span key={emoji}>
                          {emoji} <b>{n}</b>
                        </span>
                      ))}
                    </p>
                  )}
                </div>
              </article>
            ))}
          </div>
        </div>
        <footer className={x.typing} data-on={typing ? '' : undefined}>
          <span className={x.dots}>
            <i />
            <i />
            <i />
          </span>
          <b>{typing ?? ''}</b> is typing…
        </footer>
      </div>
    </>
  )
}

/* ---- B: questions, answered ---- */

/** A question and the team's answer after it, by where each is in the chat. */
const PAIRS = [
  [1, 2],
  [3, 4],
  [7, 8],
] as const

function Answers() {
  return (
    <>
      <Words centred />
      <ul className={x.pairs}>
        {PAIRS.map(([q, a]) => {
          const ask = COMMUNITY.chat[q]!
          const answer = COMMUNITY.chat[a]!
          return (
            <li key={q} className={x.pair}>
              <div className={x.ask}>
                <Avatar who={ask.who} hue={ask.hue} />
                <div>
                  <Byline who={ask.who} />
                  <p className={x.question}>{ask.text}</p>
                </div>
              </div>
              <div className={x.answer}>
                <Avatar who={answer.who} />
                <div>
                  <Byline who={answer.who} />
                  <p className={x.text}>{answer.text}</p>
                </div>
              </div>
            </li>
          )
        })}
      </ul>
    </>
  )
}

/* ---- C: the rooms ---- */

const ROOMS = [
  { name: 'announcements', says: 'What ships, the day it ships' },
  { name: 'help', says: 'Ask how anything works', busy: 'priya.s is typing' },
  { name: 'feature-requests', says: 'Say what you need next', fresh: true },
  { name: 'show-and-tell', says: 'Show what you built with it' },
] as const

function Rooms() {
  return (
    <div className={x.split}>
      <Words />
      <ul className={x.rooms}>
        {ROOMS.map((r) => (
          <li key={r.name}>
            <a className={x.roomRow} href={LINKS.discord}>
              <span className={x.hash}>#</span>
              <span className={x.roomName}>
                <b>{r.name}</b>
                <span>{r.says}</span>
              </span>
              {'busy' in r && (
                <span className={x.busy}>
                  <span className={x.dots}>
                    <i />
                    <i />
                    <i />
                  </span>
                  {r.busy}
                </span>
              )}
              {'fresh' in r && <span className={x.fresh}>New</span>}
            </a>
          </li>
        ))}
        <li>
          <a className={cx(x.roomRow, x.voice)} href={LINKS.officeHours}>
            <span className={x.hash}>
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" />
                <path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11" />
              </svg>
            </span>
            <span className={x.roomName}>
              <b>office-hours</b>
              <span>Twenty minutes with the people who build it</span>
            </span>
            <span className={x.bookIt}>Book a slot</span>
          </a>
        </li>
      </ul>
    </div>
  )
}

export function Discord({ take }: { take: DiscordTake }) {
  return (
    <section id="community" className={cx(st.scene, x.community)} aria-labelledby="community-h" data-km={KM.community}>
      <div className={st.wrap}>{take === 'a' ? <Conversation /> : take === 'b' ? <Answers /> : <Rooms />}</div>
    </section>
  )
}
