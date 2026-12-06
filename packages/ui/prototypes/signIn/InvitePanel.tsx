import { Icon } from '../../src/foundations/Icon/Icon'
import s from './lab.module.css'
import { INVITE } from './signIn'
import { TeamPicture } from './TeamPicture'

const INKS = ['var(--project-teal)', 'var(--project-indigo)', 'var(--project-clay)']

/**
 * Opened from an invitation: the team the person is joining, in place of why to sign in. Its people at work on one
 * board (Coming next's picture of a team), then what they join: its projects, how, and whose invitation it is.
 */
export function InvitePanel() {
  return (
    <div className={s.invite}>
      <div className={s.inviteHead}>
        <span className={s.inviteMark} aria-hidden="true">
          {INVITE.initials}
        </span>
        <span className={s.inviteWords}>
          <b>{INVITE.team}</b>
          <span>
            {INVITE.people} people · {INVITE.projects.length} projects
          </span>
        </span>
      </div>
      <div className={s.invitePicture}>
        <TeamPicture />
      </div>
      <ul className={s.inviteFacts}>
        <li>
          <Icon name="folder" size={13} />
          <span className={s.inviteProjects}>
            {INVITE.projects.map((name, i) => (
              <span key={name} className={s.inviteProject}>
                <i style={{ background: INKS[i % INKS.length] }} />
                {name}
              </span>
            ))}
          </span>
        </li>
        <li>
          <Icon name="agents" size={13} />
          <span>You join as a member: its projects, its board and its coordinator, with your own agents.</span>
        </li>
        <li>
          <Icon name="clock" size={13} />
          <span>
            From {INVITE.from}, until {INVITE.until}
          </span>
        </li>
      </ul>
    </div>
  )
}
