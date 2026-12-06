import type { CSSProperties } from 'react'

import { Icon, Light } from '@althar/ui/foundations'
import { Spinner } from '@althar/ui/primitives'
import { HomePrint, printSeed } from '@althar/ui/setup'

import c from '../../src/renderer/features/homes/Connect.module.css'
import { HERE, PHONE } from './relay'
import a from './art.module.css'

/*
 * The relay, drawn three ways, each in what the kit already draws with:
 *
 * A · Light: Althar's own light (the launch's, the welcome's) at the foot of the card, low and still while this Mac is
 *     reached only on its Wi-Fi, rising and drifting once it's reached from anywhere, this Mac's print lit over it.
 * B · Wire: Connect a home's drawing board: this Mac, Althar's relay and your phone, joined by lines drawn as the link
 *     stands: pencilled, marching while it connects, inked with work travelling once on, broken where it stopped.
 * C · Reach: rings of dots around this Mac's print: one, its Wi-Fi, while it's only there; out past the card's edges
 *     once it's on, your phone and your other Mac on them.
 *
 * Each comes as a card (the account's), a band (Computers) and a mini (a dialog's foot). Decoration: the words beside
 * it say what it shows.
 */

export type Style = 'light' | 'wire' | 'reach'
export type Size = 'card' | 'band' | 'mini'
/** How the relay stands, as drawn: out is signed out, never on; stopped, it was on and the sign-in or the Mac went. */
export type ArtState = 'out' | 'off' | 'connecting' | 'on' | 'stopped' | 'copied'

export const SEED = printSeed('home_7d2e19b4c05a4f3e9b61a2c8d3e4f5a6', '9c4d1e8b7a6f5c4d3e2f1a0b9c8d7e6f5a4b3c2d1e0f9a8b7c6d5e4f3a2b3f2a')

export function Art({ style, state, size }: { style: Style; state: ArtState; size: Size }) {
  if (style === 'light') return <LightArt state={state} size={size} />
  if (style === 'wire') return <WireArt state={state} size={size} />
  return <ReachArt state={state} size={size} />
}

/** The words over a drawing, where it says how the relay stands. */
export const standingOf = (state: ArtState) =>
  state === 'on'
    ? 'From anywhere'
    : state === 'connecting'
      ? 'Connecting…'
      : state === 'copied'
        ? 'Key copied'
        : state === 'stopped'
          ? 'Stopped'
          : 'Only on its Wi-Fi'

/* ---- A · Light ------------------------------------------------------------------- */

const HEIGHT: Readonly<Record<ArtState, number>> = { out: 0.36, off: 0.36, connecting: 0.45, on: 0.86, stopped: 0.12, copied: 0.14 }
/** Where the drawing is the offer itself (Computers' band, a dialog's foot), its light stands higher while it's off. */
const OFFER_HEIGHT: Readonly<Record<ArtState, number>> = { ...HEIGHT, out: 0.85, off: 0.85, stopped: 0.5 }

function LightArt({ state, size }: { state: ArtState; size: Size }) {
  const on = state === 'on'
  return (
    <div className={a.light} data-size={size} data-state={state} aria-hidden="true">
      {/* Turned on, it rises again from nothing: an answer to the press. */}
      <Light
        key={on ? 'on' : state === 'connecting' ? 'rising' : 'low'}
        height={(size === 'card' ? HEIGHT : OFFER_HEIGHT)[state]}
        motion={on ? 'drift' : 'still'}
      />
      {size !== 'mini' && (
        <span className={a.lightHere}>
          <span className={a.lightPrint} data-on={on || undefined}>
            <HomePrint seed={SEED} size={size === 'card' ? 40 : 30} lit={on} />
          </span>
          {size === 'card' && <Chip state={state} />}
        </span>
      )}
    </div>
  )
}

function Chip({ state }: { state: ArtState }) {
  return (
    <span className={a.chip} data-state={state}>
      {state === 'connecting' ? (
        <Spinner size="small" />
      ) : state === 'copied' ? (
        <Icon name="problem" size={11} />
      ) : (
        <Icon name={state === 'on' ? 'globe' : 'house'} size={11} />
      )}
      {standingOf(state)}
    </span>
  )
}

/* ---- B · Wire, as Connect a home draws a connection --------------------------------- */

/** The stage Connect a home's lines are drawn at, for each wire. */
const wiresOf = (state: ArtState): [string, string] =>
  state === 'on'
    ? ['connected', 'connected']
    : state === 'connecting'
      ? ['checking', 'draft']
      : state === 'copied' || state === 'stopped'
        ? ['refused', 'draft']
        : ['draft', 'draft']

function WireArt({ state, size }: { state: ArtState; size: Size }) {
  const [left, right] = wiresOf(state)
  const mini = size === 'mini'
  // Only the card has room for names; a band and a mini draw the three by their marks.
  const named = size === 'card'
  return (
    <div className={[c.board, a.wireBoard].join(' ')} data-size={size} data-state={state} aria-hidden="true">
      <div className={[c.card, a.wireCard].join(' ')}>
        <HomePrint seed={SEED} size={mini ? 18 : 26} lit={state === 'on'} />
        {named && (
          <span className={c.words}>
            <span className={c.name}>{HERE.name}</span>
            <span className={c.where}>{state === 'on' ? 'Linked' : state === 'stopped' ? 'Signed out' : 'mara-mbp.local'}</span>
          </span>
        )}
      </div>
      <Wire
        stage={left}
        how={!named ? '' : state === 'connecting' ? 'linking' : state === 'copied' ? 'displaced' : ''}
        broken={state === 'copied' || state === 'stopped'}
      />
      <span className={a.relayNode} data-state={state}>
        {state === 'connecting' ? (
          <Spinner size="small" />
        ) : state === 'copied' ? (
          <Icon name="problem" size={mini ? 10 : 13} />
        ) : (
          <Icon name="globe" size={mini ? 11 : 15} />
        )}
        {size === 'card' && <span className={a.relayName}>Althar’s relay</span>}
      </span>
      <Wire stage={right} how={!named || state !== 'on' ? '' : 'end to end'} broken={false} />
      <div
        className={[c.card, a.wireCard, state === 'on' ? '' : a.wirePencil].join(' ')}
        data-home=""
        data-found={state === 'on' || undefined}
      >
        <span className={c.head}>
          <span className={c.glyph}>
            <Icon name="phone" size={mini ? 11 : 15} />
          </span>
          {named && (
            <span className={c.words}>
              <span className={c.name}>{PHONE.name}</span>
              <span className={c.where}>{state === 'on' ? 'Anywhere' : 'On its Wi-Fi only'}</span>
            </span>
          )}
        </span>
      </div>
    </div>
  )
}

function Wire({ stage, how, broken }: { stage: string; how: string; broken: boolean }) {
  return (
    <div className={[c.wire, a.wire].join(' ')} data-stage={stage}>
      {how !== '' && <span className={c.how}>{how}</span>}
      <svg className={c.line} viewBox="0 0 100 12" preserveAspectRatio="none">
        {broken ? (
          <>
            <line x1="0" y1="6" x2="38" y2="6" vectorEffect="non-scaling-stroke" />
            <line x1="62" y1="6" x2="100" y2="6" vectorEffect="non-scaling-stroke" />
          </>
        ) : (
          <line x1="0" y1="6" x2="100" y2="6" vectorEffect="non-scaling-stroke" />
        )}
        {stage === 'connected' && <line className={c.comet} x1="0" y1="6" x2="100" y2="6" vectorEffect="non-scaling-stroke" />}
      </svg>
    </div>
  )
}

/* ---- C · Reach --------------------------------------------------------------------- */

/** How many rings each size draws: enough to run past its edges once it's on. */
const RINGS: Readonly<Record<Size, number>> = { card: 12, band: 9, mini: 5 }

function ReachArt({ state, size }: { state: ArtState; size: Size }) {
  const on = state === 'on'
  const step = size === 'card' ? 34 : size === 'band' ? 26 : 9
  const print = size === 'card' ? 40 : size === 'band' ? 30 : 14
  return (
    <div className={a.reach} data-size={size} data-state={state} aria-hidden="true">
      <svg className={a.rings} viewBox="-460 -460 920 920">
        {Array.from({ length: RINGS[size] }, (_, i) => i + 1).map((n) => (
          <circle
            key={n}
            className={a.ring}
            data-n={n}
            data-reached={on || (state === 'connecting' && n <= 3) || n === 1 || undefined}
            r={print / 2 + 6 + n * step}
            style={{ animationDelay: `${n * 140}ms`, '--n': n } as CSSProperties}
          />
        ))}
      </svg>
      <span className={a.reachHere} style={{ width: print, height: print }}>
        <HomePrint seed={SEED} size={print} lit={on} />
      </span>
      {size !== 'mini' && (
        <>
          <span className={a.wifi} style={{ transform: `translate(${print / 2 + 6 + step * 0.9}px, -${print / 2 + 4}px)` }}>
            Wi-Fi
          </span>
          <span
            className={a.device}
            data-on={on || undefined}
            style={{ transform: `translate(${on ? step * 4.6 : step * 0.6}px, ${on ? -step * 1.3 : step * 0.9}px)` }}
          >
            <Icon name="phone" size={11} />
            {size === 'card' && PHONE.name}
          </span>
          {on && (
            <span className={a.device} data-on="" style={{ transform: `translate(${-step * 5.4}px, ${step * 0.8}px)` }}>
              <Icon name="computer" size={11} />
              {size === 'card' && 'MacBook Air'}
            </span>
          )}
          {size === 'card' && (
            <span className={a.reachChip}>
              <Chip state={state} />
            </span>
          )}
        </>
      )}
    </div>
  )
}
