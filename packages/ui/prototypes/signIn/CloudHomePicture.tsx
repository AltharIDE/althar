import { Icon } from '../../src/foundations/Icon/Icon'
import { LiveDot } from '../../src/primitives/LiveDot/LiveDot'
import p from '../../src/screens/ComingNext/RoadmapPicture.module.css'
import s from './lab.module.css'

/** Cloud homes: a home Althar runs for you, always on, its projects working while every laptop is shut. */
export function CloudHomePicture() {
  return (
    <div className={`${p.frame} ${s.benefitFrame}`} aria-hidden="true">
      <div className={s.drawCard}>
        <div className={s.drawHead}>
          <span className={s.drawMark}>
            <Icon name="home" size={12} />
          </span>
          <b>Your home</b>
          <span className={s.drawLive}>
            <LiveDot /> Online
          </span>
        </div>
        <ul className={s.drawRows}>
          <li>
            <span className={s.drawProject} style={{ background: 'var(--project-teal)' }} />
            <span>kestrel-api</span>
            <code>3 running</code>
          </li>
          <li>
            <span className={s.drawProject} style={{ background: 'var(--project-clay)' }} />
            <span>harbor</span>
            <code>1 running</code>
          </li>
          <li>
            <Icon name="cloud" size={11} />
            <span>Althar Cloud · Frankfurt</span>
          </li>
        </ul>
      </div>
    </div>
  )
}
