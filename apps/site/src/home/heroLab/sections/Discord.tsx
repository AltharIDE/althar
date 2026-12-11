import { Logo } from '@althar/ui/foundations'
import { useEffect, useRef, useState } from 'react'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { DiscordMark } from '../../../shared/Bar'
import { KM } from '../../story/Altitude'
import { COMMUNITY } from '../../story/scenes'
import st from '../../story/Story.module.css'
import x from './Discord.module.css'

/*
 * PROTOTYPE (heroLab): the community, three fresh ways (round fourteen), the
 * lab's bar picking one (A to C). A, Wall: the questions people ask and the
 * team's answers drifting by, the rooms going the other way over them. B,
 * Doors: two ways to talk to the people who build Althar, the chat any time
 * and twenty minutes face to face, side by side. C, Ask: one box, a real
 * question typed into it, the team's answer landing under it, then the
 * next; the box is the way in. The people asking are invented, as the demo
 * projects are; what they're told is true (story/scenes.tsx COMMUNITY).
 */

export type DiscordTake = 'a' | 'b' | 'c'

const TEAM = new Set(COMMUNITY.team)
const LEAD = 'Ask how anything works, hear what ships first, and tell the people who build Althar what you need next.'

/** A question and the team's answer after it, by where each is in the chat. */
const PAIRS = [
  [3, 4],
  [1, 2],
  [7, 8],
  [5, 6],
  [9, 10],
].map(([q, a]) => ({ ask: COMMUNITY.chat[q!]!, answer: COMMUNITY.chat[a!]! }))

const initials = (name: string) =>
  name
    .split(/[\s._-]+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0]!.toUpperCase())
    .join('')

function Avatar({ who, hue, size }: { who: string; hue?: string; size?: 'small' }) {
  return TEAM.has(who) ? (
    <span className={cx(x.avatar, x.team, size === 'small' && x.smallAvatar)}>
      <Logo size={size === 'small' ? 12 : 15} />
    </span>
  ) : (
    <span className={cx(x.avatar, size === 'small' && x.smallAvatar)} style={{ background: hue }}>
      {initials(who)}
    </span>
  )
}

function Byline({ who }: { who: string }) {
  return (
    <p className={x.byline}>
      <b>{who}</b>
      {TEAM.has(who) && <span className={x.tag}>Team</span>}
    </p>
  )
}

function Join({ light }: { light?: boolean }) {
  return (
    <a className={cx(x.join, light && x.joinLight)} href={LINKS.discord}>
      <DiscordMark size={18} />
      Join on Discord
    </a>
  )
}

function Book({ light }: { light?: boolean }) {
  return (
    <a className={cx(x.book, light && x.bookLight)} href={LINKS.officeHours}>
      Book office hours
    </a>
  )
}

/** Something moving, only while it's on screen, and never with reduced motion. */
function useInView<T extends Element>() {
  const box = useRef<T>(null)
  const [on, setOn] = useState(false)
  useEffect(() => {
    const el = box.current
    if (!el || matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const io = new IntersectionObserver(([e]) => setOn(e?.isIntersecting ?? false))
    io.observe(el)
    return () => io.disconnect()
  }, [])
  return [box, on] as const
}

/* ---- A: the wall ---- */

const ROOMS = [
  { name: 'announcements', says: 'What ships, the day it ships' },
  { name: 'help', says: 'Ask how anything works' },
  { name: 'feature-requests', says: 'Say what you need next' },
  { name: 'show-and-tell', says: 'Show what you built with it' },
  { name: 'office-hours', says: 'Twenty minutes with the people who build it', voice: true },
] as const

function Wall() {
  const rooms = (copy: boolean) => (
    <ul className={x.roomRow} aria-hidden={copy || undefined}>
      {ROOMS.map((r) => (
        <li key={r.name} className={x.room}>
          <span className={x.hash}>{'voice' in r ? '🔊' : '#'}</span>
          <b>{r.name}</b>
          <span>{r.says}</span>
        </li>
      ))}
    </ul>
  )
  const pairs = (copy: boolean) => (
    <ul className={x.pairRow} aria-hidden={copy || undefined}>
      {PAIRS.map(({ ask, answer }) => (
        <li key={ask.text} className={x.pair}>
          <div className={x.said}>
            <Avatar who={ask.who} hue={ask.hue} />
            <div>
              <Byline who={ask.who} />
              <p className={x.question}>{ask.text}</p>
            </div>
          </div>
          <div className={cx(x.said, x.answer)}>
            <Avatar who={answer.who} />
            <div>
              <Byline who={answer.who} />
              <p className={x.text}>{answer.text}</p>
            </div>
          </div>
        </li>
      ))}
    </ul>
  )
  return (
    <>
      <div className={x.head}>
        <h2 id="community-h" className={st.title}>
          Built in the open. <b>Built with you.</b>
        </h2>
        <p className={x.lead}>{LEAD}</p>
        <div className={x.ways}>
          <Join />
          <Book />
        </div>
      </div>
      <div className={x.wall} aria-label="On Althar’s Discord: the rooms, and questions people ask with the team’s answers">
        <div className={cx(x.lane, x.back)}>
          <div className={x.track}>
            {rooms(false)}
            {rooms(true)}
          </div>
        </div>
        <div className={x.lane}>
          <div className={x.track}>
            {pairs(false)}
            {pairs(true)}
          </div>
        </div>
      </div>
    </>
  )
}

/* ---- B: two doors ---- */

function Doors() {
  const { ask, answer } = PAIRS[0]!
  return (
    <>
      <div className={x.headLeft}>
        <h2 id="community-h" className={st.title}>
          Talk to the people <b>who build it.</b>
        </h2>
      </div>
      <div className={x.doors}>
        <article className={x.door}>
          <span className={x.doorMark}>
            <DiscordMark size={22} />
          </span>
          <p className={x.doorKind}>Discord</p>
          <h3 className={x.doorTitle}>Chat, any time.</h3>
          <p className={x.doorSays}>{LEAD}</p>
          <div className={x.excerpt} aria-label={`${ask.who} asks: ${ask.text} ${answer.who} answers: ${answer.text}`}>
            <div className={x.said} aria-hidden="true">
              <Avatar who={ask.who} hue={ask.hue} size="small" />
              <p className={x.text}>{ask.text}</p>
            </div>
            <div className={cx(x.said, x.answer)} aria-hidden="true">
              <Avatar who={answer.who} size="small" />
              <p className={x.text}>{answer.text}</p>
            </div>
          </div>
          <Join />
        </article>
        <article className={cx(x.door, x.doorBlue)}>
          <span className={x.faces} aria-hidden="true">
            <i>B</i>
            <i>N</i>
          </span>
          <p className={x.doorKind}>Office hours</p>
          <h3 className={x.doorTitle}>Twenty minutes, face to face.</h3>
          <p className={x.doorSays}>
            A call with Balazs and Niko, who build Althar. Bring a question, a project, or whatever got in your way.
          </p>
          <ul className={x.facts}>
            <li>20 minutes</li>
            <li>A video call</li>
            <li>Booked on Cal.com</li>
          </ul>
          <Book light />
        </article>
      </div>
    </>
  )
}

/* ---- C: ask ---- */

/** How long each character takes to type, the pause before the answer lands, and how long the answer stays. */
const KEY = 32
const PAUSE = 600
const STAY = 5200

/** How long a pair takes: its question typed, the pause, and its answer staying. */
const lengthOf = (pair: number) => PAIRS[pair]!.ask.text.length * KEY + PAUSE + STAY

function Ask() {
  const [box, on] = useInView<HTMLDivElement>()
  // Whole until it's on screen: the prerender, and reduced motion, show the first pair answered.
  const [at, setAt] = useState({ pair: 0, ms: Number.POSITIVE_INFINITY })
  useEffect(() => {
    if (!on) return
    setAt((was) => (was.ms === Number.POSITIVE_INFINITY ? { pair: was.pair, ms: 0 } : was))
    const tick = window.setInterval(
      () =>
        setAt((was) => {
          const ms = was.ms + 40
          return ms < lengthOf(was.pair) ? { pair: was.pair, ms } : { pair: (was.pair + 1) % PAIRS.length, ms: 0 }
        }),
      40,
    )
    return () => window.clearInterval(tick)
  }, [on])
  const { ask, answer } = PAIRS[at.pair]!
  const typed = Math.min(ask.text.length, Math.floor(at.ms / KEY))
  const answered = at.ms >= ask.text.length * KEY + PAUSE
  return (
    <>
      <div className={x.head}>
        <h2 id="community-h" className={st.title}>
          Ask the people <b>who build it.</b>
        </h2>
      </div>
      <div ref={box} className={x.ask}>
        <a className={x.box} href={LINKS.discord} aria-label="Ask on Althar’s Discord">
          <span className={x.boxWho} aria-hidden="true">
            <Avatar who={ask.who} hue={ask.hue} />
          </span>
          <span className={x.boxText} aria-hidden="true">
            {ask.text.slice(0, typed)}
            <i className={cx(x.caret, typed === ask.text.length && x.caretIdle)} />
          </span>
          <span className={x.boxGo}>
            <DiscordMark size={17} />
            Ask on Discord
          </span>
        </a>
        <div className={x.reply} data-on={answered ? '' : undefined} aria-live="off">
          <Avatar who={answer.who} />
          <div>
            <Byline who={answer.who} />
            <p className={x.text}>{answer.text}</p>
          </div>
        </div>
        <p className={x.or}>
          Or <a href={LINKS.officeHours}>book twenty minutes with them</a>.
        </p>
      </div>
    </>
  )
}

export function Discord({ take }: { take: DiscordTake }) {
  return (
    <section id="community" className={cx(st.scene, x.community)} aria-labelledby="community-h" data-km={KM.community}>
      <div className={st.wrap}>{take === 'a' ? <Wall /> : take === 'b' ? <Doors /> : <Ask />}</div>
    </section>
  )
}
