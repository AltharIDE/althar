import { KM } from '../altitude/Altitude'
import { Anim } from './Anim'
import { ALL, ANIMS, tagOf } from './anims'
import x from './Grid.module.css'
import { Head } from './Head'

/*
 * The features: every drawing, three to a row, the same
 * size each, its name and its line under it; the newest, still experimental,
 * two to the last row, a little larger, their stage beside their name.
 */

export function Grid() {
  return (
    <section id="features" className={x.section} aria-labelledby="grid-h" data-km={KM.features}>
      <Head id="grid-h" over="Features" title="Everything around the work," beat="looked after." />
      <ul className={x.grid}>
        {ALL.map((id) => {
          const tag = tagOf(id)
          return (
            <li key={id} className={tag ? `${x.item} ${x.wide}` : x.item}>
              <Anim id={id} />
              <h3 className={x.name}>
                {ANIMS[id].name}
                {tag && <span className={x.tag}>{tag}</span>}
              </h3>
              <p className={x.line}>{ANIMS[id].line}</p>
            </li>
          )
        })}
      </ul>
    </section>
  )
}
