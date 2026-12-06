import { Icon } from '../../src/foundations/Icon/Icon'
import { Logo } from '../../src/foundations/Logo/Logo'
import { LiveDot } from '../../src/primitives/LiveDot/LiveDot'
import p from '../../src/screens/ComingNext/RoadmapPicture.module.css'
import s from './lab.module.css'

/** Claws: an agent of your own, on while you're away, and what it did overnight, on the roadmap's dotted table. */
export function ClawsPicture() {
  return (
    <div className={`${p.frame} ${s.benefitFrame}`} aria-hidden="true">
      <div className={s.drawCard}>
        <div className={s.drawHead}>
          <span className={s.drawMark}>
            <Logo size={12} />
          </span>
          <b>Your claw</b>
          <span className={s.drawLive}>
            <LiveDot pulse /> On
          </span>
        </div>
        <ul className={s.drawRows}>
          <li>
            <code>02:14</code>
            <span>Answered 3 support emails</span>
          </li>
          <li>
            <code>06:30</code>
            <span>Triaged new issues</span>
          </li>
          <li>
            <code>08:55</code>
            <span>
              <Icon name="pr" size={11} /> Drafted the release notes
            </span>
          </li>
        </ul>
      </div>
    </div>
  )
}
