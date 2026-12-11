import { Icon, Logo } from '@althar/ui/foundations'
import { type ReactNode, useEffect, useState } from 'react'

import { isOut, KIND_WORD, RELEASES, releaseUrl } from '../../../content/changelog'
import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { type LatestRelease, releaseOnce } from '../../../lib/download'
import { DiscordMark } from '../../../shared/Bar'
import { KM } from '../../story/Altitude'
import { COMMUNITY } from '../../story/scenes'
import st from '../../story/Story.module.css'
import x from './Discord.module.css'

/*
 * PROTOTYPE (heroLab): the community, eight plain ways, each showing
 * something that's there, the lab's bar picking one (A to H). Round
 * fifteen's four first. A,
 * Server: Althar's Discord as its window shows it, the rooms, #general and
 * who's in it. B, Releases: #announcements with the last releases as they
 * were posted, what each changed, from the changelog. C, Help: what people
 * ask in #help, each opening on the team's answer. D, Office hours: twenty
 * minutes with Balazs and Niko, the time where they are now, what to bring,
 * from the office hours page. Then round sixteen's, quieter: E, Line: one
 * line on the paper, the mark, the words and two links. F, Note: a few
 * words from Balazs and Niko, signed. G, Latest: the last release as
 * #announcements posted it, one slim card. H, Rooms: where to go for what,
 * a row a room. The people asking are invented, as the demo
 * projects are; what they're told is true (story/scenes.tsx COMMUNITY). No
 * take says how many are on the server.
 */

export type DiscordTake = 'a' | 'b' | 'c' | 'd' | 'e' | 'f' | 'g' | 'h'

const TEAM = new Set(COMMUNITY.team)
const LEAD = 'Ask how anything works, hear what ships first, and tell the people who build Althar what you need next.'

const initials = (name: string) =>
  name
    .split(/[\s._-]+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0]!.toUpperCase())
    .join('')

function Avatar({ who, hue, size = 32 }: { who: string; hue?: string | undefined; size?: number }) {
  const style = { width: size, height: size, fontSize: size * 0.36, ...(hue ? { background: hue } : {}) }
  return TEAM.has(who) || who === 'Althar' ? (
    <span className={cx(x.avatar, x.team)} style={style}>
      <Logo size={Math.round(size * 0.47)} />
    </span>
  ) : (
    <span className={x.avatar} style={style}>
      {initials(who)}
    </span>
  )
}

function Byline({ who, at }: { who: string; at?: string }) {
  return (
    <p className={x.byline}>
      <b>{who}</b>
      {(TEAM.has(who) || who === 'Althar') && <span className={x.tag}>Team</span>}
      {at && <time>{at}</time>}
    </p>
  )
}

function Join({ quiet }: { quiet?: boolean }) {
  return (
    <a className={quiet ? x.book : x.join} href={LINKS.discord}>
      <DiscordMark size={18} />
      Join on Discord
    </a>
  )
}

function Book() {
  return (
    <a className={x.book} href={LINKS.officeHours}>
      Book office hours
    </a>
  )
}

function Words({ title, lead, ways, centred }: { title: ReactNode; lead: string; ways: ReactNode; centred?: boolean }) {
  return (
    <div className={cx(x.words, centred && x.centred)}>
      <h2 id="community-h" className={st.title}>
        {title}
      </h2>
      <p className={x.lead}>{lead}</p>
      <div className={x.ways}>{ways}</div>
    </div>
  )
}

/** A line's words, its `code` in backticks set as code. */
function Said({ text }: { text: string }) {
  return <>{text.split('`').map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part))}</>
}

/* ---- A: the server, as its window shows it ---- */

function Hash({ voice }: { voice?: boolean | undefined }) {
  return voice ? (
    <svg className={x.glyph} viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" />
      <path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11" />
    </svg>
  ) : (
    <svg className={x.glyph} viewBox="0 0 24 24" aria-hidden="true">
      <path d="M9.5 4 7.5 20M16.5 4l-2 16M4.5 9h16M3.5 15h16" />
    </svg>
  )
}

const MEMBERS = [...new Map(COMMUNITY.chat.filter((msg) => !TEAM.has(msg.who)).map((msg) => [msg.who, msg.hue])).entries()]

function Server() {
  return (
    <>
      <Words
        centred
        title={
          <>
            Built in the open. <b>Built with you.</b>
          </>
        }
        lead={LEAD}
        ways={
          <>
            <Join />
            <Book />
          </>
        }
      />
      <div className={x.server} role="img" aria-label={COMMUNITY.label}>
        <aside className={x.rail}>
          <span className={x.guild}>
            <Logo size={22} />
          </span>
        </aside>
        <nav className={x.channels}>
          <p className={x.guildName}>
            Althar <Icon name="chevronD" size={14} />
          </p>
          {COMMUNITY.channels.map((group) => (
            <div key={group.name} className={x.group}>
              <p className={x.groupName}>{group.name}</p>
              {group.items.map((c) => (
                <p key={c.name} className={cx(x.channel, c.open && x.open, c.unread && x.unread)}>
                  <Hash voice={c.voice} />
                  {c.name}
                </p>
              ))}
            </div>
          ))}
        </nav>
        <div className={x.room}>
          <header className={x.roomTop}>
            <Hash />
            <b>general</b>
            <span>{COMMUNITY.topic}</span>
          </header>
          <div className={x.messages}>
            {COMMUNITY.chat.map((msg, i) => (
              <article key={i} className={x.message}>
                <Avatar who={msg.who} hue={msg.hue} />
                <div>
                  <Byline who={msg.who} at={msg.at.replace('Today at ', '')} />
                  <p className={x.text}>{msg.text}</p>
                  {msg.reactions && (
                    <p className={x.reactions}>
                      {msg.reactions.map(([emoji, n]) => (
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
          <p className={x.composer}>
            <Icon name="plus" size={15} />
            Message #general
          </p>
        </div>
        <aside className={x.members}>
          <p className={x.groupName}>Team</p>
          {COMMUNITY.team.map((who) => (
            <p key={who} className={x.member}>
              <Avatar who={who} size={28} />
              {who}
            </p>
          ))}
          <p className={x.groupName}>Members</p>
          {MEMBERS.map(([who, hue]) => (
            <p key={who} className={x.member}>
              <Avatar who={who} hue={hue} size={28} />
              {who}
            </p>
          ))}
        </aside>
      </div>
    </>
  )
}

/* ---- B: #announcements, the last releases as posted ---- */

const POSTED = RELEASES.filter(isOut).slice(0, 3)
const posted = (iso: string) => new Date(iso).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', timeZone: 'UTC' })

function Releases() {
  return (
    <div className={x.split}>
      <Words
        title={
          <>
            Hear what ships, <b>the day it ships.</b>
          </>
        }
        lead="Every release is posted in #announcements, with what changed. Ask about it in #help, or say what should come next."
        ways={
          <>
            <Join />
            <Book />
          </>
        }
      />
      <div className={x.channelCard}>
        <header className={x.roomTop}>
          <Hash />
          <b>announcements</b>
          <span>What ships, the day it ships</span>
        </header>
        <div className={x.posts}>
          {POSTED.map((r) => (
            <article key={r.version} className={x.message}>
              <Avatar who="Althar" />
              <div>
                <Byline who="Althar" at={posted(r.date)} />
                <p className={x.postTitle}>
                  Althar {r.version}: {r.title}
                </p>
                <ul className={x.changes}>
                  {r.changes.slice(0, 2).map((c) => (
                    <li key={c.text}>
                      <span className={x.kind} data-kind={c.kind}>
                        {KIND_WORD[c.kind]}
                      </span>
                      <span>
                        <Said text={c.text} />
                      </span>
                    </li>
                  ))}
                </ul>
                <a className={x.notes} href={releaseUrl(r.version)}>
                  Everything in {r.version}
                </a>
              </div>
            </article>
          ))}
        </div>
      </div>
    </div>
  )
}

/* ---- C: #help, each question opening on its answer ---- */

/** A question and the team's answer after it, by where each is in the chat. */
const PAIRS = [
  [3, 4],
  [1, 2],
  [5, 6],
  [7, 8],
  [9, 10],
].map(([q, a]) => ({ ask: COMMUNITY.chat[q!]!, answer: COMMUNITY.chat[a!]! }))

function Help() {
  const [open, setOpen] = useState(0)
  return (
    <div className={x.split}>
      <Words
        title={
          <>
            Ask anything. <b>Hear back from the team.</b>
          </>
        }
        lead="Asked in #help, answered by the people who build Althar. Ask yours, or book twenty minutes and ask face to face."
        ways={
          <>
            <Join />
            <Book />
          </>
        }
      />
      <div className={x.channelCard}>
        <header className={x.roomTop}>
          <Hash />
          <b>help</b>
          <span>Ask how anything works</span>
        </header>
        <ul className={x.questions}>
          {PAIRS.map(({ ask, answer }, i) => (
            <li key={ask.text} className={x.qa} data-open={i === open ? '' : undefined}>
              <button type="button" className={x.q} aria-expanded={i === open} onClick={() => setOpen(i === open ? -1 : i)}>
                <Avatar who={ask.who} hue={ask.hue} size={28} />
                <span className={x.qText}>
                  <span className={x.asker}>{ask.who}</span>
                  {ask.text}
                </span>
                <Icon name="chevronD" size={16} />
              </button>
              {i === open && (
                <div className={x.a}>
                  <Avatar who={answer.who} size={28} />
                  <div>
                    <Byline who={answer.who} />
                    <p className={x.text}>{answer.text}</p>
                  </div>
                </div>
              )}
            </li>
          ))}
        </ul>
      </div>
    </div>
  )
}

/* ---- D: office hours ---- */

/** Where Balazs and Niko are (officeHours/OfficeHours.tsx). */
const ZONES = [
  { city: 'Toronto', zone: 'America/Toronto' },
  { city: 'London', zone: 'Europe/London' },
] as const

/** Examples of what to bring, from the office hours page. */
const BRING = [
  'Getting Althar running on your repository',
  'A bug you’re running into',
  'Something you wish Althar did',
  'Anything else on your mind',
]

/** The time where each of them is, to the minute; nothing in the prerender, so the page never shows the build's time. */
function useTimeThere() {
  const [times, setTimes] = useState<readonly string[] | null>(null)
  useEffect(() => {
    const formats = ZONES.map(({ zone }) => new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', timeZone: zone }))
    const tick = () => setTimes(formats.map((f) => f.format(new Date())))
    tick()
    const every = window.setInterval(tick, 15_000)
    return () => window.clearInterval(every)
  }, [])
  return times
}

function OfficeHours() {
  const times = useTimeThere()
  return (
    <div className={x.split}>
      <Words
        title={
          <>
            Twenty minutes with <b>the people who build it.</b>
          </>
        }
        lead="A video call with Balazs and Niko, booked on Cal.com. Bring a repository, a bug or an idea, or just say hello. Between calls, they’re on Discord."
        ways={<Join quiet />}
      />
      <div className={x.booking}>
        <div className={x.bookingTop}>
          <span className={x.faces} aria-hidden="true">
            <i>B</i>
            <i>N</i>
          </span>
          <div>
            <p className={x.bookingName}>Office hours</p>
            <p className={x.bookingWho}>With Balazs and Niko, who build Althar</p>
          </div>
        </div>
        <ul className={x.meta}>
          <li>
            <Icon name="clock" size={15} />
            20 minutes
          </li>
          <li>
            <Icon name="computer" size={15} />
            Video call
          </li>
          <li>Free</li>
        </ul>
        <div className={x.clocks}>
          {ZONES.map(({ city }, i) => (
            <p key={city} className={x.clock}>
              <span>{city}</span>
              <b>{times?.[i] ?? '–'}</b>
            </p>
          ))}
        </div>
        <div className={x.bring}>
          <p className={x.groupName}>What to bring</p>
          <ul>
            {BRING.map((b) => (
              <li key={b}>{b}</li>
            ))}
          </ul>
        </div>
        <a className={x.pick} href={LINKS.officeHours}>
          Pick a time
          <Icon name="chevron" size={15} />
        </a>
      </div>
    </div>
  )
}

/* ---- E: one line ---- */

function Line() {
  return (
    <div className={x.line}>
      <span className={x.lineMark}>
        <DiscordMark size={22} />
      </span>
      <div className={x.lineWords}>
        <h2 id="community-h" className={x.lineTitle}>
          Built in the open, <b>with you.</b>
        </h2>
        <p>Ask how anything works, hear what ships first, and say what should come next.</p>
      </div>
      <p className={x.lineWays}>
        <a href={LINKS.discord}>
          Join on Discord
          <Icon name="chevron" size={14} />
        </a>
        <a href={LINKS.officeHours}>
          Office hours
          <Icon name="chevron" size={14} />
        </a>
      </p>
    </div>
  )
}

/* ---- F: a few words from the team ---- */

function Note() {
  return (
    <div className={x.note}>
      <span className={x.faces} aria-hidden="true">
        <i>B</i>
        <i>N</i>
      </span>
      <h2 id="community-h" className={x.noteSaid}>
        “We read everything said on our Discord, and most of what we build next starts there. <b>Come and tell us what you need.</b>”
      </h2>
      <p className={x.signed}>Balazs and Niko, who build Althar</p>
      <div className={x.ways}>
        <Join quiet />
        <Book />
      </div>
    </div>
  )
}

/* ---- G: the last release, as posted ---- */

/** The latest release's version and day, from GitHub; the changelog's newest until it answers. */
function useLatest() {
  const [latest, setLatest] = useState<LatestRelease | null>(null)
  useEffect(() => {
    let live = true
    void releaseOnce().then((r) => live && setLatest(r))
    return () => {
      live = false
    }
  }, [])
  const newest = POSTED[0]!
  const version = latest?.tag_name?.replace(/^v/, '') ?? newest.version
  const known = RELEASES.find((r) => r.version === version)
  return { version, title: known?.title ?? null, date: latest?.published_at ?? newest.date }
}

function Latest() {
  const latest = useLatest()
  return (
    <div className={x.latest}>
      <Words
        centred
        title={
          <>
            Built in the open. <b>Built with you.</b>
          </>
        }
        lead="Every release is posted on our Discord the day it ships. Ask about it, or say what should come next."
        ways={
          <>
            <Join quiet />
            <Book />
          </>
        }
      />
      <a className={x.posted} href={LINKS.discord}>
        <Avatar who="Althar" size={36} />
        <span className={x.postedWords}>
          <span className={x.postedWhere}>
            <Hash />
            announcements
            <time>{posted(latest.date)}</time>
          </span>
          <b>
            Althar {latest.version} is out{latest.title ? `: ${latest.title}` : '.'}
          </b>
        </span>
        <Icon name="chevron" size={16} />
      </a>
    </div>
  )
}

/* ---- H: where to go for what ---- */

const ROOMS = [
  { room: 'announcements', what: 'Every release, the day it ships, and what changed', href: LINKS.discord },
  { room: 'help', what: 'Ask how anything works; the people who build it answer', href: LINKS.discord },
  { room: 'feature-requests', what: 'Say what Althar should do next', href: LINKS.discord },
  { room: 'office-hours', what: 'Twenty minutes with Balazs and Niko, on a call', href: LINKS.officeHours, voice: true },
]

function Rooms() {
  return (
    <div className={x.rooms}>
      <div className={x.roomsWords}>
        <h2 id="community-h" className={cx(st.title, st.quiet)}>
          Built in the open. <b>Built with you.</b>
        </h2>
        <p className={x.lead}>Althar’s Discord is where it’s talked about, asked about and decided on.</p>
      </div>
      <ul className={x.roomList}>
        {ROOMS.map((room) => (
          <li key={room.room}>
            <a href={room.href}>
              <span className={x.roomName}>
                <Hash voice={room.voice} />
                {room.room}
              </span>
              <span className={x.roomWhat}>{room.what}</span>
              <Icon name="chevron" size={15} />
            </a>
          </li>
        ))}
      </ul>
    </div>
  )
}

const TAKES: Record<DiscordTake, () => ReactNode> = {
  a: Server,
  b: Releases,
  c: Help,
  d: OfficeHours,
  e: Line,
  f: Note,
  g: Latest,
  h: Rooms,
}

export function Discord({ take }: { take: DiscordTake }) {
  const Take = TAKES[take]
  const quiet = take >= 'e'
  return (
    <section
      id="community"
      className={cx(st.scene, x.community, quiet && x.quietScene)}
      aria-labelledby="community-h"
      data-km={KM.community}
    >
      <div className={st.wrap}>
        <Take />
      </div>
    </section>
  )
}
