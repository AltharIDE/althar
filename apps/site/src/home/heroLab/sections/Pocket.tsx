import { Logo } from '@althar/ui/foundations'

import { cx } from '../../../lib/cx'
import { KM } from '../../story/Altitude'
import light from '../light.webp'
import { Phone } from './Phone'
import x from './Pocket.module.css'

/*
 * PROTOTYPE (heroLab): the phone app, coming soon, after the features' grid,
 * as picked (round thirteen's Light, round seventeen's Centred heading): the
 * pill, the hero's size of words and the line over the phone standing in
 * Aurora's light, as the hero's window does, what it would tell you landing
 * beside it. The app isn't out: nothing here says when, and nothing asks
 * anything of you yet.
 */

const SOON = 'Coming soon to iPhone and Android'
const LINE =
  'What needs you reaches you wherever you are. Answer a question, allow a command or accept the work, and your agents carry on at home.'

/** What the app would tell you, as a phone's notifications show it. */
const NOTES = [
  { at: 'now', title: 'Lantern has a question', body: 'Choose how captions follow the playhead' },
  { at: '2m ago', title: 'Ledger is ready to accept', body: 'Keep quotes and newlines intact in CSV exports' },
  { at: '9m ago', title: 'Atlas asks to run a command', body: 'bun run tiles:preview' },
] as const

/** The notifications tilted alone, each toward the phone, or the phone and they turned together as one scene. */
export type PocketTilt = 'cards' | 'scene'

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

export function Pocket({ tilt = 'cards' }: { tilt?: PocketTilt }) {
  return (
    <section id="phone" className={x.pocket} aria-labelledby="phone-h" data-km={KM.pocket}>
      <div className={x.wrap}>
        <div className={x.head}>
          <p className={x.soon}>
            <i aria-hidden="true" />
            {SOON}
          </p>
          <h2 id="phone-h" className={x.title}>
            Your agents, <em>in your pocket.</em>
          </h2>
          <p className={x.line}>{LINE}</p>
        </div>
        <div className={x.desk} style={{ backgroundImage: `url(${light})` }} data-tilt={tilt}>
          <div className={x.stage}>
            <Phone screen="deck" className={x.deskPhone} />
            <Note note={NOTES[0]} className={x.n1} />
            <Note note={NOTES[1]} className={x.n2} />
            <Note note={NOTES[2]} className={x.n3} />
          </div>
        </div>
      </div>
    </section>
  )
}
