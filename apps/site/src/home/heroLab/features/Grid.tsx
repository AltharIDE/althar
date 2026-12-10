import { Anim } from './Anim'
import { ALL, ANIMS } from './anims'
import x from './Grid.module.css'
import { Head } from './Head'

/* PROTOTYPE (heroLab), features, A, "Grid": all twelve, three to a row, the same size each: the drawing, its name, its line. */

export function Grid() {
  return (
    <section className={x.section} aria-labelledby="grid-h">
      <Head id="grid-h" over="Features" title="Everything around the work," beat="looked after." />
      <ul className={x.grid}>
        {ALL.map((id) => (
          <li key={id} className={x.item}>
            <Anim id={id} />
            <h3 className={x.name}>{ANIMS[id].name}</h3>
            <p className={x.line}>{ANIMS[id].line}</p>
          </li>
        ))}
      </ul>
    </section>
  )
}
