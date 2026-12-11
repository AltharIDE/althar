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
 * moment after the features' grid, as picked (round thirteen's Light): the
 * words over the phone standing in Aurora's light, as the hero's window
 * does, what it would tell you landing beside it. The app isn't out: nothing
 * here says when, and the one way on is to hear first where it's being made.
 */

const SOON = 'Coming soon to iPhone and Android'
const LINE =
  'What needs you reaches you wherever you are. Answer a question, allow a command or accept the work, and your agents carry on at home.'

function Soon() {
  return (
    <p className={x.soon}>
      <i aria-hidden="true" />
      {SOON}
    </p>
  )
}

function Hear() {
  return (
    <a className={x.hear} href={LINKS.discord}>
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

/** The words over the phone standing in Aurora's light. */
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

export function Pocket() {
  return (
    <section id="phone" className={x.pocket} aria-labelledby="phone-h" data-km={KM.pocket}>
      <div className={x.wrap}>
        <InLight />
      </div>
    </section>
  )
}
