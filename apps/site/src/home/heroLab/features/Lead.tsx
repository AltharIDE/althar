import { Anim } from './Anim'
import { ANIMS, type AnimId } from './anims'
import { Head } from './Head'
import x from './Lead.module.css'

/*
 * PROTOTYPE (heroLab), features, B, "Lead": one drawing large across the
 * width, the one the night site led with too (every plan you pay for); then
 * eight smaller, four to a row; then the last few in words alone.
 */

const LEAD: AnimId = 'accounts'
const SMALL: readonly AnimId[] = ['worktrees', 'conflicts', 'automations', 'workspaces', 'canvas', 'voice', 'queue', 'skills']
const WORDS: readonly AnimId[] = ['servers', 'load', 'storage']

export function Lead() {
  return (
    <section className={x.section} aria-labelledby="lead-h">
      <Head id="lead-h" over="Features" title="Everything around the work," beat="looked after." />
      <div className={x.lead}>
        <div className={x.words}>
          <h3 className={x.big}>{ANIMS[LEAD].name}</h3>
          <p className={x.bigLine}>{ANIMS[LEAD].line}</p>
        </div>
        <Anim id={LEAD} />
      </div>
      <ul className={x.small}>
        {SMALL.map((id) => (
          <li key={id}>
            <Anim id={id} />
            <h3 className={x.name}>{ANIMS[id].name}</h3>
            <p className={x.line}>{ANIMS[id].line}</p>
          </li>
        ))}
      </ul>
      <ul className={x.rest} aria-label="And">
        {WORDS.map((id) => (
          <li key={id}>
            <b>{ANIMS[id].name}</b> {ANIMS[id].line}
          </li>
        ))}
      </ul>
    </section>
  )
}
