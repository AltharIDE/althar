import { Logo } from '@althar/ui/foundations'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { DiscordMark } from '../../../shared/Bar'
import { KM } from '../../story/Altitude'
import light from '../light.webp'
import { Phone } from './Phone'
import x from './Pocket.module.css'

/*
 * PROTOTYPE (heroLab): the phone app, coming soon, as the page's second loud
 * moment after the features' grid, three ways, the lab's bar picking one (X
 * to Z). X, Light: the words over the phone standing in Aurora's light, as
 * the hero's window does, what it would tell you landing beside it. Y,
 * Cobalt: one band of Althar's blue, the words in white, the phone rising
 * out of its foot. Z, Trio: three of its screens fanned, what needs you in
 * the middle, a project's board and a task's thread either side, a word on
 * each under them. The app isn't out: nothing here says when, and the one
 * way on is to hear first where it's being made.
 */

export type PocketTake = 'x' | 'y' | 'z'

const SOON = 'Coming soon to iPhone and Android'
const LINE =
  'What needs you reaches you wherever you are. Answer a question, allow a command or accept the work, and your agents carry on at home.'

function Soon({ onBlue }: { onBlue?: boolean }) {
  return (
    <p className={cx(x.soon, onBlue && x.soonBlue)}>
      <i aria-hidden="true" />
      {SOON}
    </p>
  )
}

function Hear({ onBlue }: { onBlue?: boolean }) {
  return (
    <a className={cx(x.hear, onBlue && x.hearBlue)} href={LINKS.discord}>
      <DiscordMark size={18} />
      Hear first on Discord
    </a>
  )
}

/** What the app would tell you, as a phone's notifications show it. */
const NOTES = [
  { at: 'now', title: 'Lantern has a question', body: 'Choose how captions follow the playhead' },
  { at: '2m ago', title: 'Ledger is ready to accept', body: 'Keep quotes and newlines intact in CSV exports' },
  { at: '9m ago', title: 'Atlas asks to run a command', body: 'bun run tiles:preview' },
] as const

function Note({ note, className }: { note: (typeof NOTES)[number]; className?: string }) {
  return (
    <div className={cx(x.note, className)} aria-hidden="true">
      <span className={x.app}>
        <Logo size={17} />
      </span>
      <span className={x.noteText}>
        <span className={x.noteTop}>
          <b>{note.title}</b>
          <time>{note.at}</time>
        </span>
        <span>{note.body}</span>
      </span>
    </div>
  )
}

/** X: the words over the phone standing in Aurora's light. */
function InLight() {
  return (
    <>
      <div className={x.head}>
        <Soon />
        <h2 id="phone-h" className={x.title}>
          Your agents, <em>in your pocket.</em>
        </h2>
        <p className={x.line}>{LINE}</p>
        <Hear />
      </div>
      <div className={x.desk} style={{ backgroundImage: `url(${light})` }}>
        <Phone screen="deck" className={x.deskPhone} />
        <Note note={NOTES[0]} className={x.n1} />
        <Note note={NOTES[1]} className={x.n2} />
        <Note note={NOTES[2]} className={x.n3} />
      </div>
    </>
  )
}

/** Y: one band of Althar's blue, the phone rising out of its foot. */
function Cobalt() {
  return (
    <div className={x.band}>
      <div className={x.bandWords}>
        <Soon onBlue />
        <h2 id="phone-h" className={x.title}>
          Step away. <em>Stay in the loop.</em>
        </h2>
        <p className={x.line}>{LINE}</p>
        <Hear onBlue />
      </div>
      <div className={x.rise}>
        <Note note={NOTES[0]} className={x.riseNote} />
        <Phone screen="deck" className={x.risePhone} />
      </div>
    </div>
  )
}

const THREE = [
  { screen: 'board', name: 'Every project', says: 'Each one’s board: what needs you, what’s running, what’s next.' },
  { screen: 'deck', name: 'What needs you', says: 'Questions, permissions and finished work, one card at a time.' },
  { screen: 'thread', name: 'Every task', says: 'Its thread with its lead, to read or to steer.' },
] as const

/** Z: three of its screens fanned, a word on each under them. */
function Trio() {
  return (
    <>
      <div className={x.head}>
        <Soon />
        <h2 id="phone-h" className={x.title}>
          All of Althar, <em>wherever you are.</em>
        </h2>
        <Hear />
      </div>
      <div className={x.fan}>
        {THREE.map((t, i) => (
          <Phone key={t.screen} screen={t.screen} className={cx(x.fanPhone, x[`f${i}`])} still={t.screen !== 'deck'} />
        ))}
      </div>
      <ul className={x.says}>
        {THREE.map((t) => (
          <li key={t.screen}>
            <b>{t.name}</b>
            <span>{t.says}</span>
          </li>
        ))}
      </ul>
    </>
  )
}

export function Pocket({ take }: { take: PocketTake }) {
  return (
    <section id="phone" className={cx(x.pocket, x[take])} aria-labelledby="phone-h" data-km={KM.pocket}>
      <div className={x.wrap}>{take === 'x' ? <InLight /> : take === 'y' ? <Cobalt /> : <Trio />}</div>
    </section>
  )
}
