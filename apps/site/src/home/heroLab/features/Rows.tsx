import { Anim } from './Anim'
import { ANIMS, AREAS } from './anims'
import { Head } from './Head'
import x from './Rows.module.css'

/* PROTOTYPE (heroLab), features, F, "Rows": an area to a row, its name at the left, its drawings across, a name and a line under each. */

export function Rows() {
  return (
    <section className={x.section} aria-labelledby="rows-h">
      <Head id="rows-h" over="Features" title="Everything around the work," beat="looked after." />
      <div className={x.areas}>
        {AREAS.map((a) => (
          <section key={a.name} className={x.area} aria-label={a.name}>
            <h3 className={x.areaName}>{a.name}</h3>
            <ul className={x.items}>
              {a.items.map((id) => (
                <li key={id}>
                  <Anim id={id} />
                  <h4 className={x.name}>{ANIMS[id].name}</h4>
                  <p className={x.line}>{ANIMS[id].line}</p>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </section>
  )
}
