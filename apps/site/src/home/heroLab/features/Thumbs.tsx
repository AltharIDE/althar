import { Crop } from './Crop'
import { FEATURES, type FeatureId } from './features'
import { Head } from './Head'
import x from './Thumbs.module.css'

/*
 * PROTOTYPE (heroLab), features, H, "Thumbnails": eight features, two to a
 * row, each beside a small cut of the real screen it's on, its name and a
 * line: a list you can read down, with the app in sight all the way.
 */

const SHOWN = ['plan', 'together', 'review', 'findings', 'canvas', 'browser', 'automations', 'home'] as const satisfies readonly FeatureId[]

export function Thumbs() {
  return (
    <section className={x.section} aria-labelledby="thumbs-h">
      <Head id="thumbs-h" over="Features" title="Everything around the work," beat="looked after." />
      <ul className={x.list}>
        {SHOWN.map((id) => {
          const f = FEATURES[id]
          return (
            <li key={id} className={x.item}>
              <Crop id={f.shows.shot} region={f.shows.region} className={x.thumb} />
              <div className={x.words}>
                <h3 className={x.name}>{f.name}</h3>
                <p className={x.line}>{f.line}</p>
              </div>
            </li>
          )
        })}
      </ul>
    </section>
  )
}
