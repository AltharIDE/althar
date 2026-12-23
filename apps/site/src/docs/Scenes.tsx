import { Brand, BrandMark, Icon, type IconName } from '@althar/ui/foundations'
import { type CSSProperties, useId } from 'react'

import { Agent } from '../content/agents'
import { cx } from '../lib/cx'
import { AgentMark } from '../shared/AgentMark'
import s from './Scenes.module.css'

/*
 * Where work runs, drawn as the home page draws Althar at work, in its light
 * tone: a lit paper ground with a field of dots, each computer a round node
 * with its name and what it does under it, the home ringed as the light's
 * centre, and the lines between them lit from cobalt to violet. Every size
 * is taken from the scene's width, so it reads the same in the column and
 * on a phone. Its words are text, read in order; nothing in it can be pressed.
 */

/** A scene's width is 100; its height is given with it. A point is where on it, in those units. */
interface Point {
  x: number
  y: number
}

interface Role {
  says: string
  /** Its number in the order things happen, where the scene numbers them. */
  n?: string
  /** The home's part, marked as Althar's own. */
  home?: true
  agents?: readonly Agent[]
}

interface Place extends Point {
  name: string
  icon: IconName | 'host'
  roles: readonly Role[]
  /** The light's centre: rings round it. */
  home?: true
  /** Several of it: nodes stacked behind. */
  several?: true
}

interface Wire {
  from: Point
  to: Point
  /** How far its curve rises (negative) or falls between its ends. */
  bend?: number
}

const LEADS = [Agent.Claude, Agent.Codex] as const

function Node({ place }: { place: Place }) {
  return (
    <div className={cx(s.place, place.home && s.home)} style={{ '--x': place.x, '--y': place.y } as CSSProperties}>
      {place.home && (
        <>
          <i className={s.ringA} />
          <i className={s.ringB} />
        </>
      )}
      <span className={cx(s.node, place.several && s.several)}>
        {place.icon === 'host' ? <BrandMark brand={Brand.GitHub} size={16} /> : <Icon name={place.icon} size={16} />}
      </span>
      <b className={s.name}>{place.name}</b>
      <span className={s.roles}>
        {place.roles.map((role) => (
          <span key={role.says} className={cx(s.role, role.home && s.homeRole)}>
            {role.n && <b className={s.n}>{role.n}</b>}
            {role.agents?.map((agent) => (
              <AgentMark key={agent} agent={agent} size={11} />
            ))}
            {role.says}
          </span>
        ))}
      </span>
    </div>
  )
}

/** A scene: its ground, its lines under its computers, and its labels over them. */
function Scene({ height, places, wires }: { height: number; places: readonly Place[]; wires: readonly Wire[] }) {
  const id = useId().replace(/:/g, '')
  return (
    <div className={s.scene} style={{ '--h': height } as CSSProperties}>
      <div className={s.ground} />
      <div className={s.dots} />
      <svg className={s.wires} viewBox={`0 0 100 ${height}`} aria-hidden="true">
        <defs>
          <linearGradient id={`${id}-lit`} gradientUnits="userSpaceOnUse" x1="0" x2="100" y1="0" y2="0">
            <stop offset="0" stopColor="#2b3bff" />
            <stop offset="0.6" stopColor="#4f42f6" />
            <stop offset="1" stopColor="#7a3ff0" />
          </linearGradient>
          <marker id={`${id}-head`} viewBox="0 0 10 10" refX="7" refY="5" markerWidth="3.2" markerHeight="3.2" orient="auto-start-reverse">
            <path d="M2 2 7.5 5 2 8" fill="none" stroke="#4f42f6" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
          </marker>
        </defs>
        {wires.map((wire, i) => {
          const { from, to, bend = 0 } = wire
          const dx = (to.x - from.x) / 3
          const d = `M${from.x} ${from.y} C${from.x + dx} ${from.y + bend}, ${to.x - dx} ${to.y + bend}, ${to.x} ${to.y}`
          return (
            <g key={i}>
              <path d={d} className={s.line} stroke={`url(#${id}-lit)`} markerEnd={`url(#${id}-head)`} />
            </g>
          )
        })}
      </svg>
      {places.map((place) => (
        <Node key={place.name} place={place} />
      ))}
      <div className={s.vig} />
    </div>
  )
}

/* ---- Four setups ---- */

interface Setup {
  title: string
  says: string
  awake: boolean
  sleeps: string
  places: readonly Place[]
  wires: readonly Wire[]
}

const Y = 22
const r = 5.2

const SETUPS: readonly Setup[] = [
  {
    title: 'Everything on this computer',
    says: 'Where everyone starts, with nothing to set up.',
    awake: false,
    sleeps: 'Work stops while it sleeps',
    places: [
      {
        x: 50,
        y: Y,
        name: 'This computer',
        icon: 'computer',
        home: true,
        roles: [{ says: 'The window' }, { says: 'Its home', home: true }, { says: 'Agents', agents: LEADS }],
      },
    ],
    wires: [],
  },
  {
    title: 'This computer, with workers',
    says: 'Tasks run on Linux machines of yours, so your computer stays free.',
    awake: false,
    sleeps: 'Workers keep at it while it sleeps; nothing new starts',
    places: [
      {
        x: 27,
        y: Y,
        name: 'This computer',
        icon: 'computer',
        home: true,
        roles: [{ says: 'The window' }, { says: 'Its home', home: true }],
      },
      { x: 75, y: Y, name: 'Workers', icon: 'worker', several: true, roles: [{ says: 'Agents', agents: LEADS }] },
    ],
    wires: [{ from: { x: 27 + r, y: Y }, to: { x: 75 - r - 1.5, y: Y } }],
  },
  {
    title: 'A home on a server',
    says: 'A server that stays on runs the work; you look in over SSH or a network you reach.',
    awake: true,
    sleeps: 'Work carries on while your computer sleeps',
    places: [
      { x: 25, y: Y, name: 'Your computer', icon: 'computer', roles: [{ says: 'A window on it' }] },
      {
        x: 75,
        y: Y,
        name: 'A server',
        icon: 'home',
        home: true,
        roles: [
          { says: 'Its home', home: true },
          { says: 'Agents', agents: LEADS },
        ],
      },
    ],
    wires: [{ from: { x: 25 + r, y: Y }, to: { x: 75 - r - 1.5, y: Y } }],
  },
  {
    title: 'A home on a server, with workers',
    says: 'The most room: a home that stays on, and tasks spread over workers.',
    awake: true,
    sleeps: 'Work carries on while your computer sleeps',
    places: [
      { x: 16, y: Y, name: 'Your computer', icon: 'computer', roles: [{ says: 'A window on it' }] },
      { x: 50, y: Y, name: 'A server', icon: 'home', home: true, roles: [{ says: 'Its home', home: true }] },
      { x: 84, y: Y, name: 'Workers', icon: 'worker', several: true, roles: [{ says: 'Agents', agents: LEADS }] },
    ],
    wires: [
      { from: { x: 16 + r, y: Y }, to: { x: 50 - r - 1.5, y: Y } },
      { from: { x: 50 + r, y: Y }, to: { x: 84 - r - 1.5, y: Y } },
    ],
  },
]

/** Four ways to set Althar up, a scene each, with whether its work goes on while your computer sleeps. */
export function Setups() {
  return (
    <div className={s.setups}>
      {SETUPS.map((setup, i) => (
        <section key={setup.title} className={s.setup}>
          <Scene height={52} places={setup.places} wires={setup.wires} />
          <div className={s.words}>
            <p className={s.title}>
              <span>{String(i + 1).padStart(2, '0')}</span>
              {setup.title}
            </p>
            <p className={s.says}>{setup.says}</p>
            <p className={cx(s.sleeps, setup.awake && s.awake)}>{setup.sleeps}</p>
          </div>
        </section>
      ))}
    </div>
  )
}

/*
 * ---- A task's round trip, as a sequence ----
 *
 * As Stripe's docs draw a flow: the steps in words first, then a lane for each
 * party, its colour on a short bar by its name and a line down from it, and
 * the steps across them in order, each a small card, an arrow into it from
 * the party that acts and out of it to the one that receives, a bar on each
 * line where that party is at work. What a party does by itself sits on its
 * own line.
 */

type Tone = 'worker' | 'home' | 'host'

const LANES: readonly { name: string; tone: Tone }[] = [
  { name: 'A worker', tone: 'worker' },
  { name: 'The home', tone: 'home' },
  { name: 'Your code host', tone: 'host' },
]

type Beat = { from: number; to: number; says: string; often?: true } | { at: number; does: string }

const BEATS: readonly Beat[] = [
  { from: 1, to: 0, says: 'Start the task' },
  { from: 2, to: 0, says: 'Fetch the code' },
  { at: 0, does: 'Lead works' },
  { at: 0, does: 'Review' },
  { from: 0, to: 1, says: 'Commits at Ship' },
  { from: 0, to: 2, says: 'Push the branch' },
  { from: 1, to: 2, says: 'Open the PR' },
]

const STEPS = [
  'The home starts the task on a worker, sending only what your code host doesn’t have.',
  'The worker fetches the code from your code host, with a sign-in the home lends it.',
  'The lead works in the task’s folder there: its setup, runs, tests and dev servers.',
  'Another maker’s model reviews it there, in a copy of its own.',
  'At Ship, the worker sends its new commits home.',
  'It pushes the branch to your code host, with the home’s sign-in.',
  'The home opens the pull request.',
] as const

const at = (lane: number) => ({ '--k': lane }) as CSSProperties

/** One task on a worker: the steps in words, then drawn across the worker, the home and your code host. */
export function Trip() {
  return (
    <div className={s.sequence}>
      <ol className={s.seqSteps}>
        {STEPS.map((step, i) => (
          <li key={step}>
            <span>{i + 1}</span>
            {step}
          </li>
        ))}
      </ol>
      <div className={s.diagram}>
        <ol className={s.parties}>
          {LANES.map((lane) => (
            <li key={lane.name} className={s[lane.tone]}>
              {lane.name}
            </li>
          ))}
        </ol>
        <ol className={s.beats}>
          {BEATS.map((beat, i) => {
            const n = <b className={s.beatN}>{i + 1}</b>
            if ('at' in beat)
              return (
                <li key={i} className={s.self}>
                  <i className={cx(s.active, s[LANES[beat.at]!.tone])} style={at(beat.at)} />
                  <span className={s.card} style={at(beat.at)}>
                    {n}
                    {beat.does}
                  </span>
                </li>
              )
            const a = Math.min(beat.from, beat.to)
            const b = Math.max(beat.from, beat.to)
            return (
              <li
                key={i}
                className={cx(s.message, beat.to < beat.from && s.back, beat.often && s.often)}
                style={{ '--a': a, '--b': b } as CSSProperties}
              >
                <i className={cx(s.active, s[LANES[beat.from]!.tone])} style={at(beat.from)} />
                <i className={cx(s.active, s[LANES[beat.to]!.tone])} style={at(beat.to)} />
                <span className={s.card}>
                  {n}
                  {beat.says}
                </span>
              </li>
            )
          })}
        </ol>
      </div>
    </div>
  )
}
