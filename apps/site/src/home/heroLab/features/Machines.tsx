import { Brand, BrandMark, Icon, type IconName } from '@althar/ui/foundations'
import type { CSSProperties, ReactNode } from 'react'

import { cx } from '../../../lib/cx'
import d from '../../bodies/desktop/Drawings.module.css'
import m from './Machines.module.css'

/*
 * PROTOTYPE (heroLab): the two newest features, workers and homes, drawn as
 * the night site's smaller drawings are (Drawings.tsx, whose classes these
 * build on), in its light tone: white cards on the paper, one cobalt light,
 * every size taken from the drawing's width. Pictures: nothing in them can
 * be pressed, and each reads as its label.
 */

function Stage({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className={d.box} role="img" aria-label={label}>
      <div className={cx(d.stage, d.small, d.light)}>
        <div className={d.scene}>{children}</div>
      </div>
    </div>
  )
}

const mark = (brand: Brand) => (
  <span className={d.mk}>
    <BrandMark brand={brand} size={16} />
  </span>
)

const icon = (name: IconName) => (
  <span className={m.icon}>
    <Icon name={name} size={16} />
  </span>
)

const WORKERS = [
  { name: 'box-1', by: Brand.ClaudeCode, task: 'Build the sign-in page', load: 9 },
  { name: 'box-2', by: Brand.Codex, task: 'Sign webhook payloads', load: 6 },
  { name: 'box-3', by: Brand.ClaudeCode, task: 'Rotate the secrets', load: 4 },
]

/** Your computer at the top, wired to three workers, each running a task's agent and sending its work back. */
export function WorkersDrawing() {
  return (
    <Stage label="Your Mac sends three tasks to three Linux workers of yours; each runs its agent there and sends its work back as checkpoints">
      <div className={d.under} />
      <div className={cx(d.card, d.hub, d.lit)}>
        {icon('computer')}
        <span className={d.what}>
          <b>Your Mac</b>
          <small>3 tasks on workers</small>
        </span>
      </div>
      <svg className={d.wires} viewBox="0 0 100 40" preserveAspectRatio="none" aria-hidden="true">
        {[18, 50, 82].map((x) => (
          <path key={x} d={`M50 0 C50 20 ${x} 18 ${x} 40`} vectorEffect="non-scaling-stroke" />
        ))}
      </svg>
      <div className={d.trio}>
        {WORKERS.map((w, i) => (
          <div key={w.name} className={cx(d.card, m.worker)} style={{ '--i': i } as CSSProperties}>
            <span className={m.box}>
              {icon('worker')}
              <code>{w.name}</code>
              <small>Linux</small>
            </span>
            <span className={m.job}>
              {mark(w.by)}
              <span>{w.task}</span>
            </span>
            <span className={m.cells}>
              {Array.from({ length: 12 }, (_, k) => (
                <i key={k} data-on={k < w.load || undefined} />
              ))}
            </span>
            <small className={m.back}>
              <i /> Checkpoint sent
            </small>
          </div>
        ))}
      </div>
    </Stage>
  )
}

const RUNNING = [
  { by: Brand.ClaudeCode, task: 'Build the sign-in page', w: 64 },
  { by: Brand.Codex, task: 'Sign webhook payloads', w: 40 },
  { by: Brand.ClaudeCode, task: 'Review the retry policy', w: 82 },
]

/** Your computer asleep at the left; a server, its home, still at work at the right. */
export function HomesDrawing() {
  return (
    <Stage label="Your Mac asleep, and a Linux server as Althar's home, still running three tasks">
      <div className={d.under} />
      <div className={m.pair}>
        <div className={cx(d.card, m.mac)}>
          {icon('computer')}
          <span className={d.what}>
            <b>Your Mac</b>
            <small className={m.asleep}>Asleep</small>
          </span>
        </div>
        <svg className={m.link} viewBox="0 0 100 10" preserveAspectRatio="none" aria-hidden="true">
          <path d="M0 5 H100" vectorEffect="non-scaling-stroke" />
        </svg>
        <div className={cx(d.card, d.lit, m.home)}>
          <span className={m.homeHead}>
            {icon('home')}
            <span className={d.what}>
              <b>home-1</b>
              <small>Linux server · always on</small>
            </span>
            <i className={m.live} />
          </span>
          <ol className={m.running}>
            {RUNNING.map((t) => (
              <li key={t.task}>
                {mark(t.by)}
                <span>{t.task}</span>
                <i style={{ '--w': `${t.w}%` } as CSSProperties} />
              </li>
            ))}
          </ol>
        </div>
      </div>
      <p className={m.note}>Lid closed · 3 tasks running</p>
    </Stage>
  )
}
