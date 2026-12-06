import type { ReactNode } from 'react'

import { Icon } from '@althar/ui/foundations'
import { HomePrint, printSeed } from '@althar/ui/setup'

import { HERE, type PhoneLink, phoneLinkOf, type RelayModel } from './relay'
import s from './phone.module.css'
import { phoneWords as w } from './words'

/*
 * The phone beside the Mac, drawn in the phone app's own tokens and words (althar-mobile: src/ui/tokens.ts, HomeRow,
 * the header's strip, the Homes and Why sheets); the phone app is React Native and doesn't run in this page. It is on
 * the Mac's Wi-Fi, or away on 5G. Away, it reaches the Mac through the relay where that's on; where it isn't, the
 * strip under the header says it can't be reached right now, and Why says what would let it: with no relay names, that
 * it's reachable only on its own Wi-Fi and how to turn the relay on; with them, only what it can know.
 */

export type Sheet = null | 'homes' | 'why'

const SEED = printSeed('home_7d2e19b4c05a4f3e9b61a2c8d3e4f5a6', '9c4d1e8b7a6f5c4d3e2f1a0b9c8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f3a2b3f2a')

const NEEDS = [
  { id: 1, project: 'kestrel-api', ink: '#2f8f83', title: 'Rate-limit the token endpoint', line: 'Ready for review · 2 files' },
  {
    id: 2,
    project: 'kestrel-web',
    ink: '#b4694a',
    title: 'Checkout: keep the basket on sign-in',
    line: 'Asks which Stripe account to use',
  },
  { id: 3, project: 'harbor', ink: '#6f8a4f', title: 'Nightly export to S3', line: 'Plan ready to start' },
]

const standing = (link: PhoneLink): [string, 'ok' | 'off' | 'bad'] =>
  link === 'home' || link === 'relay' ? [w.live, 'ok'] : link === 'connecting' ? [w.connecting, 'off'] : [w.cant, 'off']

export function Phone({ model, sheet, onSheet }: { model: RelayModel; sheet: Sheet; onSheet: (sheet: Sheet) => void }) {
  const link = phoneLinkOf(model.state)
  const live = link === 'home' || link === 'relay'
  return (
    <div className={s.phone} aria-label="The phone">
      <div className={s.screen}>
        <StatusBar away={model.state.away} />
        <header className={s.band}>
          <button type="button" className={s.print} onClick={() => onSheet('homes')} aria-label={w.homes}>
            <HomePrint seed={SEED} size={34} lit={live} />
          </button>
          <span className={s.page}>{HERE.name}</span>
        </header>
        {link === 'unreached' && (
          <div className={s.strip}>
            <Icon name="offline" size={14} />
            <span className={s.stripWords}>{w.strip} · as of 08:12</span>
            <button type="button" className={s.stripAction} onClick={() => onSheet('why')}>
              {w.why}
            </button>
          </div>
        )}
        <main className={s.body}>
          <span className={s.section}>{w.needsYou}</span>
          {NEEDS.map((one) => (
            <div key={one.id} className={s.card} data-stale={link === 'unreached' || undefined}>
              <span className={s.cardProject}>
                <i style={{ background: one.ink }} />
                {one.project}
              </span>
              <span className={s.cardTitle}>{one.title}</span>
              <span className={s.cardLine}>{one.line}</span>
            </div>
          ))}
        </main>
        <nav className={s.dock} aria-hidden="true">
          <span className={s.dockOn}>
            <Icon name="house" size={18} />
            Home
          </span>
          <span>
            <Icon name="folder" size={18} />
            Projects
          </span>
          <span>
            <Icon name="gear" size={18} />
            Settings
          </span>
        </nav>
        {sheet !== null && (
          <>
            <button type="button" className={s.scrim} aria-label="Close" onClick={() => onSheet(null)} />
            <section className={s.sheet} aria-label={sheet === 'homes' ? w.homes : w.why}>
              <span className={s.grabber} />
              {sheet === 'homes' ? (
                <Homes link={link} onWhy={() => onSheet('why')} />
              ) : (
                <Why model={model} link={link} onDone={() => onSheet(null)} />
              )}
            </section>
          </>
        )}
      </div>
    </div>
  )
}

function StatusBar({ away }: { away: boolean }) {
  return (
    <div className={s.status}>
      <span>15:40</span>
      <span className={s.island} />
      <span className={s.net}>
        <svg width="16" height="10" viewBox="0 0 16 10" aria-hidden="true">
          {[0, 1, 2, 3].map((i) => (
            <rect key={i} x={i * 4} y={7 - i * 2.2} width="3" height={3 + i * 2.2} rx="0.8" />
          ))}
        </svg>
        {away ? (
          <span className={s.cell}>5G</span>
        ) : (
          <svg width="14" height="10" viewBox="0 0 14 10" aria-hidden="true">
            <path d="M7 9.6 4.9 7.4a3 3 0 0 1 4.2 0L7 9.6Zm-3.6-3.7L2 4.5a7 7 0 0 1 10 0l-1.4 1.4a5 5 0 0 0-7.2 0ZM.6 3.1-.8 1.7a11 11 0 0 1 15.6 0l-1.4 1.4a9 9 0 0 0-12.8 0Z" />
          </svg>
        )}
        <span className={s.battery}>
          <i />
        </span>
      </span>
    </div>
  )
}

/** The Homes sheet: the open home by its print, where it's reached, and how it stands. */
function Homes({ link, onWhy }: { link: PhoneLink; onWhy: () => void }) {
  const [words, tone] = standing(link)
  const address = link === 'relay' ? w.viaRelay : HERE.address
  return (
    <div className={s.sheetBody}>
      <span className={s.heading}>{w.homes}</span>
      <div className={s.group}>
        <button type="button" className={s.homeRow} onClick={onWhy}>
          <HomePrint seed={SEED} size={40} lit={tone === 'ok'} />
          <span className={s.homeWords}>
            <span className={s.label}>{HERE.name}</span>
            <span className={link === 'relay' ? s.via : s.mono}>
              {link === 'relay' && <Icon name="globe" size={11} />}
              {address}
            </span>
          </span>
          <span className={s.state}>
            <i className={tone === 'ok' ? s.dotOk : s.dotOff} />
            {words}
          </span>
        </button>
      </div>
      <div className={s.group}>
        <Row icon="plus">{w.pairAnother}</Row>
        <Row icon="gear" border>
          {w.settings}
        </Row>
      </div>
    </div>
  )
}

function Row({ icon, children, border = false }: { icon: 'plus' | 'gear'; children: ReactNode; border?: boolean }) {
  return (
    <span className={[s.row, border && s.rowBorder].filter(Boolean).join(' ')}>
      <span className={s.circle}>
        <Icon name={icon} size={16} />
      </span>
      <span className={s.label}>{children}</span>
      <Icon name="chevron" size={13} className={s.chev} />
    </span>
  )
}

/** Why: the connection in plain words, and the one way on. */
function Why({ model, link, onDone }: { model: RelayModel; link: PhoneLink; onDone: () => void }) {
  const said =
    link === 'home'
      ? { ...w.direct, more: null, action: w.done }
      : link === 'relay'
        ? { ...w.relayed, more: null, action: w.done }
        : link === 'connecting'
          ? { title: `Connecting to ${HERE.name}`, body: 'Through Althar’s relay.', more: null, action: w.done }
          : { ...(model.state.known ? w.notNow : w.onlyHome), more: w.carriesOn, action: w.tryNow }
  return (
    <div className={s.sheetBody}>
      <span className={s.heading}>{said.title}</span>
      <span className={s.para}>{said.body}</span>
      {said.more !== null && <span className={s.paraQuiet}>{said.more}</span>}
      <button type="button" className={s.pill} onClick={onDone}>
        {said.action}
      </button>
    </div>
  )
}
