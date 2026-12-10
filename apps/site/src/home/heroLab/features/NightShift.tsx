import { type CSSProperties, useRef } from 'react'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { night as n, Night, Readout, Window } from '../../../shared/night/Night'
import { Review } from '../../bodies/desktop/Review'
import { CanvasAtWork } from '../../bodies/kit/CanvasAtWork'
import { HOME_STORY, HomeAtWork } from '../../bodies/kit/HomeAtWork'
import { roundOf } from '../../bodies/kit/loop'
import { CalmProject } from '../CalmProject'
import { RUNS } from '../Foot'
import { ROUND, useChapters } from '../Screen'
import { DarkTokens } from './DarkTokens'
import x from './NightShift.module.css'

/*
 * PROTOTYPE (heroLab), features, B, "Night shift": a band of the changelog's
 * night in the daylight page (shared/night: its warm dark, its grain, the
 * planet's edge lit cobalt, its instruments along the top). In it the app
 * runs live in its own dark theme, as coders keep it, through four stops on a
 * log down the left, each a feature: the board, a review by another lab, the
 * canvas, and the home. They turn by themselves while the band is in sight
 * (not with motion reduced), a hairline filling over the one playing; press
 * one to go to it.
 */

type Stop = 'board' | 'review' | 'canvas' | 'home'

const STOPS: readonly { id: Stop; name: string; line: string }[] = [
  {
    id: 'board',
    name: 'One board',
    line: 'Ask once. The coordinator plans it, one agent builds it, another reviews it, and it comes to you to merge.',
  },
  {
    id: 'review',
    name: 'Reviewed by another lab',
    line: 'Every change is read by a model from another lab and fixed until it’s clean, before it reaches you.',
  },
  { id: 'canvas', name: 'Drawn on a canvas', line: 'Ask for a page and the lead draws it. Comment, and the next version answers.' },
  { id: 'home', name: 'Only what needs you', line: 'Across every project, the calls that wait on you, each answered where it is.' },
]
const IDS = STOPS.map((s) => s.id)

/** How long each stop stays before the next: one round of its loop. The review's piece loops on its own clock, about this long. */
const LENGTH: Record<Stop, number> = { board: ROUND.project, review: 12_000, canvas: ROUND.canvas, home: roundOf(HOME_STORY) }
const length = (one: Stop) => LENGTH[one]

function View({ on }: { on: Stop }) {
  if (on === 'board') return <CalmProject />
  if (on === 'review') return <Review flush />
  if (on === 'canvas') return <CanvasAtWork />
  return <HomeAtWork />
}

export function NightShift() {
  const box = useRef<HTMLDivElement>(null)
  const { on, turn, turning, pick } = useChapters(box, IDS, length)
  return (
    <section ref={box} className={x.section} aria-labelledby="night-h">
      <DarkTokens />
      <Night head className={x.band}>
        <Window
          className={x.window}
          deck={
            <>
              <Readout label="Agents" href="/docs/agents">
                <b>{RUNS.length}</b>
              </Readout>
              <Readout label="Systems" href="/docs" at="mid">
                <b>3</b>
              </Readout>
              <Readout label="Price" href={LINKS.repo} at="end">
                <b>Free</b>
              </Readout>
            </>
          }
        >
          <div className={cx(n.head, x.head)}>
            <p className={n.over}>
              <span className={n.overLit}>Inside</span>
              <span>the app, in its dark theme</span>
            </p>
            <h2 id="night-h" className={n.headline}>
              Built for the night shift.
            </h2>
            <p className={n.why}>Light by day, and dark when you'd rather. Here it is at work, as most of you will run it.</p>
          </div>
          <div className={x.tour}>
            <ol className={x.stops}>
              {STOPS.map((stop, i) => (
                <li key={stop.id}>
                  <button type="button" className={x.stop} aria-pressed={stop.id === on} onClick={() => pick(stop.id)}>
                    <span className={x.track} aria-hidden="true">
                      {stop.id === on && (
                        <i
                          key={`${turn}-${turning}`}
                          data-turning={turning || undefined}
                          style={{ '--length': `${LENGTH[stop.id]}ms` } as CSSProperties}
                        />
                      )}
                    </span>
                    <span className={x.num}>{String(i + 1).padStart(2, '0')}</span>
                    <b>{stop.name}</b>
                    <span className={x.line}>{stop.line}</span>
                  </button>
                </li>
              ))}
            </ol>
            <div className={x.screen} data-fit-box="" data-dark="" data-view={on}>
              <View key={turn} on={on} />
            </div>
          </div>
        </Window>
      </Night>
    </section>
  )
}
