import { Icon } from '@althar/ui/foundations'

import { LINKS } from '../../../content/facts'
import { DiscordMark } from '../../../shared/Bar'
import { KM } from '../../story/Altitude'
import st from '../../story/Story.module.css'
import x from './Discord.module.css'

/*
 * PROTOTYPE (heroLab): the community, as picked (round sixteen's Line): one
 * line on the paper between two hairlines, Discord's mark, the words and two
 * links, the server and office hours. Nothing says how many are on it.
 */

export function Discord() {
  return (
    <section id="community" className={x.community} aria-labelledby="community-h" data-km={KM.community}>
      <div className={st.wrap}>
        <div className={x.line}>
          <span className={x.mark}>
            <DiscordMark size={22} />
          </span>
          <div className={x.words}>
            <h2 id="community-h" className={x.title}>
              Built in the open, <b>with you.</b>
            </h2>
            <p>Ask how anything works, hear what ships first, and say what should come next.</p>
          </div>
          <p className={x.ways}>
            <a href={LINKS.discord}>
              Join on Discord
              <Icon name="chevron" size={14} />
            </a>
            <a href={LINKS.officeHours}>
              Office hours
              <Icon name="chevron" size={14} />
            </a>
          </p>
        </div>
      </div>
    </section>
  )
}
