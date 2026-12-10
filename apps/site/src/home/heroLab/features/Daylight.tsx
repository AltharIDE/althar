import { Bento } from '../../bodies/desktop/Bento'
import d from './Daylight.module.css'

/*
 * PROTOTYPE (heroLab), features, A, "Bento": the earlier page's features
 * section (bodies/desktop/Bento.tsx), its twelve tiles on a six-column grid,
 * brought into daylight: the redesign's type over them, most of them on the
 * page's paper, and the five the earlier page drew at night still at night, a
 * nod to the coders' dark themes.
 */

export function Daylight() {
  return (
    <section className={d.section} aria-labelledby="features-h">
      <div className={d.head}>
        <p className={d.over}>Inside Althar</p>
        <h2 id="features-h" className={d.title}>
          Everything around the work, <em>looked after.</em>
        </h2>
        <p className={d.lead}>
          Plans that run out, conflicts, worktrees, merge queues, skills and servers: the things you used to keep in your head, handled
          where you can see them.
        </p>
      </div>
      <div className={d.bento}>
        <Bento />
      </div>
    </section>
  )
}
