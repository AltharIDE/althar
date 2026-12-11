import { Icon, Logo } from '@althar/ui/foundations'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { DiscordMark } from '../../../shared/Bar'
import { KM } from '../../story/Altitude'
import light from '../light.webp'
import { Phone } from './Phone'
import x from './Pocket.module.css'

/*
 * PROTOTYPE (heroLab): the phone app, coming soon, after the features' grid,
 * as picked (round thirteen's Light): the phone standing in Aurora's light,
 * as the hero's window does, what it would tell you landing beside it. Its
 * heading laid out five ways, the lab's bar picking one (1 to 5). 1, Centred:
 * as it was, the pill, the hero's size of words, the line and the button
 * over the picture. 2, Split: the pill and the words at the left, the line
 * and the button at the right, on their foot. 3, Beside: the words in a
 * column beside the picture. 4, Inside: the words in the picture, over the
 * light at its top left, the phone at its right. 5, Quiet: as the features'
 * heading is, a small line over it, its size, the button a link. The app
 * isn't out: nothing here says when, and the one way on is to hear first
 * where it's being made.
 */

export type PocketHead = '1' | '2' | '3' | '4' | '5'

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

function Desk({ className }: { className?: string }) {
  return (
    <div className={cx(x.desk, className)} style={{ backgroundImage: `url(${light})` }}>
      <Phone screen="deck" className={x.deskPhone} />
      <Note note={NOTES[0]} className={x.n1} />
      <Note note={NOTES[1]} className={x.n2} />
      <Note note={NOTES[2]} className={x.n3} />
    </div>
  )
}

function Title() {
  return (
    <h2 id="phone-h" className={x.title}>
      Your agents, <em>in your pocket.</em>
    </h2>
  )
}

function Heading({ head }: { head: PocketHead }) {
  if (head === '5')
    return (
      <div className={cx(x.head, x.quiet)}>
        <p className={x.over}>Coming soon · iPhone and Android</p>
        <Title />
        <p className={x.line}>{LINE}</p>
        <a className={x.link} href={LINKS.discord}>
          Hear first on Discord
          <Icon name="chevron" size={14} />
        </a>
      </div>
    )
  if (head === '2')
    return (
      <div className={x.split}>
        <div className={x.splitStart}>
          <Soon />
          <Title />
        </div>
        <div className={x.splitEnd}>
          <p className={x.line}>{LINE}</p>
          <Hear />
        </div>
      </div>
    )
  return (
    <div className={cx(x.head, head !== '1' && x.start)}>
      <Soon />
      <Title />
      <p className={x.line}>{LINE}</p>
      <Hear />
    </div>
  )
}

export function Pocket({ head }: { head: PocketHead }) {
  return (
    <section id="phone" className={cx(x.pocket, x[`head${head}`])} aria-labelledby="phone-h" data-km={KM.pocket}>
      <div className={x.wrap}>
        {head === '3' ? (
          <div className={x.beside}>
            <Heading head={head} />
            <Desk />
          </div>
        ) : head === '4' ? (
          <div className={x.inside}>
            <Desk />
            <Heading head={head} />
          </div>
        ) : (
          <>
            <Heading head={head} />
            <Desk />
          </>
        )}
      </div>
    </section>
  )
}
