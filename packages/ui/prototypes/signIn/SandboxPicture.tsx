import { Brand } from '../../src/foundations/brands/brands'
import { Icon } from '../../src/foundations/Icon/Icon'
import { BrandMark } from '../../src/foundations/Marks/Marks'
import { LiveDot } from '../../src/primitives/LiveDot/LiveDot'
import p from '../../src/screens/ComingNext/RoadmapPicture.module.css'
import s from './lab.module.css'

/** Cloud sandboxes: tasks running in Althar Cloud, each in a sandbox of its own, while the laptop sleeps. */
export function SandboxPicture() {
  return (
    <div className={`${p.frame} ${s.benefitFrame}`} aria-hidden="true">
      <div className={s.drawCard}>
        <div className={s.drawHead}>
          <span className={s.drawMark}>
            <Icon name="cloud" size={12} />
          </span>
          <b>Althar Cloud</b>
          <span className={s.drawQuiet}>
            <Icon name="computer" size={11} /> asleep
          </span>
        </div>
        <ul className={s.drawRows}>
          <li>
            <BrandMark brand={Brand.ClaudeCode} size={11} />
            <span>Partial refunds</span>
            <LiveDot />
          </li>
          <li>
            <BrandMark brand={Brand.Codex} size={11} />
            <span>Webhook retries</span>
            <LiveDot />
          </li>
          <li>
            <BrandMark brand={Brand.ClaudeCode} size={11} />
            <span>Flaky checkout test</span>
            <LiveDot />
          </li>
        </ul>
      </div>
    </div>
  )
}
