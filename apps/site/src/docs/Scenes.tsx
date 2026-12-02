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

/** A step's number, set where it happens, for a legend under the scene to say. */
interface Mark {
  n: string
  at: Point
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
function Scene({
  height,
  places,
  wires,
  marks = [],
}: {
  height: number
  places: readonly Place[]
  wires: readonly Wire[]
  marks?: readonly Mark[]
}) {
  const id = useId().replace(/:/g, '')
  return (
    <div className={s.scene} style={{ '--h': height } as CSSProperties}>
      <div className={s.ground} />
      <div className={s.dots} />
      <svg className={s.wires} viewBox={`0 0 100 ${height}`} aria-hidden="true">
        <defs>
          <linearGradient id={`${id}-lit`} x1="0" x2="1" y1="0" y2="0">
            <stop offset="0" stopColor="#2b3bff" />
            <stop offset="0.6" stopColor="#4f42f6" />
            <stop offset="1" stopColor="#7a3ff0" />
          </linearGradient>
          <marker id={`${id}-head`} viewBox="0 0 10 10" refX="7" refY="5" markerWidth="4.2" markerHeight="4.2" orient="auto-start-reverse">
            <path d="M1 1.5 8 5 1 8.5z" fill="#4f42f6" />
          </marker>
          <filter id={`${id}-glow`} x="-20%" y="-50%" width="140%" height="200%">
            <feGaussianBlur stdDeviation="0.7" />
          </filter>
        </defs>
        {wires.map((wire, i) => {
          const { from, to, bend = 0 } = wire
          const dx = (to.x - from.x) / 3
          const d = `M${from.x} ${from.y} C${from.x + dx} ${from.y + bend}, ${to.x - dx} ${to.y + bend}, ${to.x} ${to.y}`
          return (
            <g key={i}>
              <path d={d} className={s.glow} stroke={`url(#${id}-lit)`} filter={`url(#${id}-glow)`} />
              <path d={d} className={s.line} stroke={`url(#${id}-lit)`} markerEnd={`url(#${id}-head)`} />
            </g>
          )
        })}
      </svg>
      {places.map((place) => (
        <Node key={place.name} place={place} />
      ))}
      {marks.map((mark) => (
        <b key={mark.n} className={s.mark} style={{ '--x': mark.at.x, '--y': mark.at.y } as CSSProperties}>
          {mark.n}
        </b>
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
    sleeps: 'Workers stop too while it sleeps',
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
    wires: [{ from: { x: 27 + r, y: Y }, to: { x: 75 - r - 1.5, y: Y }, bend: -7 }],
  },
  {
    title: 'A home on a server',
    says: 'A server that stays on runs the work; you look in from anywhere.',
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
    wires: [{ from: { x: 25 + r, y: Y }, to: { x: 75 - r - 1.5, y: Y }, bend: -7 }],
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
      { from: { x: 16 + r, y: Y }, to: { x: 50 - r - 1.5, y: Y }, bend: -6 },
      { from: { x: 50 + r, y: Y }, to: { x: 84 - r - 1.5, y: Y }, bend: -6 },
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

/* ---- A task's round trip ---- */

const T = 26

const TRIP: { places: readonly Place[]; wires: readonly Wire[]; marks: readonly Mark[] } = {
  places: [
    { x: 16, y: T, name: 'A worker', icon: 'worker', roles: [{ says: 'The lead', agents: [Agent.Claude] }] },
    { x: 50, y: T, name: 'The home', icon: 'home', home: true, roles: [{ says: 'The review', home: true, agents: [Agent.Codex] }] },
    { x: 84, y: T, name: 'Your code host', icon: 'host', roles: [{ says: 'The pull request' }] },
  ],
  wires: [
    { from: { x: 49, y: T - 5.6 }, to: { x: 18, y: T - 6.2 }, bend: -20 },
    { from: { x: 21.6, y: T + 0.6 }, to: { x: 43.6, y: T + 0.6 }, bend: -4 },
    { from: { x: 55.6, y: T }, to: { x: 77.6, y: T }, bend: -5 },
  ],
  marks: [
    { n: '01', at: { x: 33.5, y: 7.4 } },
    { n: '02', at: { x: 32.6, y: T - 2.4 } },
    { n: '03', at: { x: 56.5, y: T - 7 } },
    { n: '04', at: { x: 66.6, y: T - 3.2 } },
  ],
}

const STEPS = [
  'The home sends the task’s code to a worker, as a git bundle.',
  'The lead works there, and its work comes back every few seconds.',
  'Another maker’s model reviews it, on the home.',
  'The home pushes it and opens the pull request.',
] as const

/** One task on a worker: its code out from the home, its work back, reviewed there, and published from there; then the steps, in words. */
export function Trip() {
  return (
    <div className={s.tripWrap}>
      <Scene height={44} places={TRIP.places} wires={TRIP.wires} marks={TRIP.marks} />
      <ol className={s.steps}>
        {STEPS.map((step, i) => (
          <li key={step}>
            <b>{String(i + 1).padStart(2, '0')}</b>
            {step}
          </li>
        ))}
      </ol>
    </div>
  )
}
