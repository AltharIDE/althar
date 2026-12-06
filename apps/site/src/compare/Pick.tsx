import { Logo } from '@althar/ui/foundations'

import { checkedOn, type Comparison } from '../content/compare'
import { INSTALL, LINKS } from '../content/facts'
import { CLOSE } from '../content/home'
import { cx } from '../lib/cx'
import { useDownload } from '../lib/download'
import s from './Compare.module.css'
import { RivalMark } from './Names'

/*
 * What every direction ends on: who should pick which, bringing work over
 * from the other tool, the day its facts were checked, and the download.
 */

/** Who should pick which: the other tool first, said as plainly as Althar's. */
export function Pick({ c, className }: { c: Comparison; className?: string }) {
  return (
    <div className={cx(s.pick, className)}>
      <div>
        <h3 className={s.pickName}>
          <RivalMark c={c} size={22} />
          <span>Pick {c.rival.name} if</span>
        </h3>
        <ul>
          {c.pick.rival.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      </div>
      <div>
        <h3 className={s.pickName}>
          <Logo size={22} />
          <span>Pick Althar if</span>
        </h3>
        <ul>
          {c.pick.althar.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      </div>
    </div>
  )
}

const Arrow = () => (
  <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
    <path d="M3 8h10M9 4l4 4-4 4" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
)

/** Bringing work over from the other tool, where Althar can: the words, and what becomes what. */
export function Move({ c, className }: { c: Comparison; className?: string }) {
  if (!c.move) return null
  return (
    <div className={cx(s.move, className)}>
      <div>
        <h2 className={s.h2}>{c.move.title}</h2>
        <p className={s.lead}>{c.move.body}</p>
      </div>
      <ul className={s.path} aria-label="What becomes what">
        <li>
          <RivalMark c={c} size={16} />
          <span>
            <b>A worktree</b> of {c.rival.name}’s
          </span>
        </li>
        <li>
          <Arrow />
          <span>
            <b>A task</b> on the board
          </span>
        </li>
        <li>
          <Arrow />
          <span>
            <b>Its conversation</b> as the task’s history
          </span>
        </li>
      </ul>
    </div>
  )
}

/** The day the other tool's facts were checked, against what, and where to say one is wrong. */
export function Checked({ c, className }: { c: Comparison; className?: string }) {
  return (
    <p className={cx(s.checked, className)}>
      Checked on {checkedOn(c)} against{' '}
      {c.sources.map((source, i) => (
        <span key={source.href}>
          {i > 0 && ' and '}
          <a href={source.href}>{source.name}</a>
        </span>
      ))}
      . {c.rival.name} is its owner’s trademark; Althar isn’t affiliated with it. Got one wrong, or out of date?{' '}
      <a href={LINKS.issues}>Tell us on GitHub</a>.
    </p>
  )
}

/** The download, as the home page words it, before the footer. */
export function End({ className }: { className?: string }) {
  const download = useDownload()
  return (
    <div className={cx(s.end, className)}>
      <h2 className={s.title}>
        {CLOSE.title[0]}
        <br />
        <b>{CLOSE.title[1]}</b>
      </h2>
      <div className={s.endGet}>
        <div className={s.ctas}>
          <a className={s.get} href={download.href}>
            {download.pending ? 'Download' : download.label}
          </a>
          <a className={s.star} href={LINKS.repo}>
            Star on GitHub
          </a>
        </div>
        <div className={s.install}>
          <span className={s.label}>Install</span>
          <code>
            <span aria-hidden="true">$ </span>
            {INSTALL.brew}
          </code>
        </div>
      </div>
    </div>
  )
}
