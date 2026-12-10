import { useRef } from 'react'

import { useGrain } from '../../../shared/grain'
import { CanvasAtWork } from '../../bodies/kit/CanvasAtWork'
import { CalmProject } from '../CalmProject'
import light from '../light.webp'
import { DarkTokens } from './DarkTokens'
import x from './DayAndNight.module.css'

/*
 * PROTOTYPE (heroLab), features, C, "Day and night": the hero's roles carried
 * on, the section split in two. The designers' half by day, on the paper, the
 * canvas on a small desk in Aurora's light, live in the app's light theme; the engineers'
 * half by night, in the changelog's warm dark with its grain, the board live
 * in the app's dark theme, as coders keep it. Each half names three of its
 * features; under them, design engineers get both.
 */

const DAY = [
  { name: 'A canvas for every page', line: 'Leads draw pages and diagrams. Comment, and the next version answers.' },
  { name: 'Point at the page', line: 'Open what you’re building beside the conversation, and point at what to change.' },
  { name: 'Say it, don’t type it', line: 'Dictate to the coordinator or any task, transcribed on your computer.' },
] as const

const NIGHT = [
  { name: 'Ten at once', line: 'Each task in a worktree of its own, so no two agents ever work in the same files.' },
  { name: 'Reviewed by another lab', line: 'Every change read by a model from another lab, and fixed until it’s clean.' },
  { name: 'Conflicts, settled', line: 'Each lead settles its own; stacked changes merge in order, through your host’s queue.' },
] as const

function Features({ items }: { items: readonly { name: string; line: string }[] }) {
  return (
    <ul className={x.features}>
      {items.map((f) => (
        <li key={f.name}>
          <b>{f.name}</b>
          <span>{f.line}</span>
        </li>
      ))}
    </ul>
  )
}

export function DayAndNight() {
  const grain = useRef<HTMLDivElement>(null)
  useGrain(grain, 7)
  return (
    <section className={x.section} aria-labelledby="halves-h">
      <DarkTokens />
      <h2 id="halves-h" className={x.sr}>
        For designers by day, for engineers by night
      </h2>
      <div className={x.halves}>
        <article className={x.day} aria-labelledby="day-h">
          <p className={x.over}>
            <span>By day</span> Designers
          </p>
          <h3 id="day-h" className={x.title}>
            Draw it. Point at it. <em>Change it.</em>
          </h3>
          <div className={x.desk} style={{ backgroundImage: `url(${light})` }}>
            <div className={x.screen} data-fit-box="">
              <CanvasAtWork />
            </div>
          </div>
          <Features items={DAY} />
        </article>
        <article className={x.night} aria-labelledby="night-half-h">
          <div className={x.sky} aria-hidden="true">
            <div className={x.haze} />
            <div ref={grain} className={x.grain} />
          </div>
          <p className={x.over}>
            <span>By night</span> Engineers
          </p>
          <h3 id="night-half-h" className={x.title}>
            Ten agents at once. <em>None in each other’s way.</em>
          </h3>
          <div className={x.desk}>
            <div className={x.screen} data-fit-box="" data-dark="">
              <CalmProject />
            </div>
          </div>
          <Features items={NIGHT} />
        </article>
      </div>
      <p className={x.both}>
        <span>Design engineers</span> get both halves, in the same window.
      </p>
    </section>
  )
}
