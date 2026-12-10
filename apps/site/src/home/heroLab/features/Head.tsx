import { FEATURES, type FeatureId } from './catalog'
import k from './Head.module.css'

/* PROTOTYPE (heroLab): a take's head, and a feature's name in its two halves. */

/** A feature's name, the quiet half grey and the beat in ink, as the hero's roles are. */
export function Name({ id }: { id: FeatureId }) {
  const [quiet, beat] = FEATURES[id].name
  return (
    <>
      <span className={k.quiet}>{quiet}</span> {beat}
    </>
  )
}

/** A section's head: what's over it, its title (its beat in the italic), and a line. */
export function Head({
  id,
  over,
  title,
  beat,
  lead,
  start,
}: {
  id: string
  over: string
  title: string
  beat: string
  lead?: string
  start?: boolean
}) {
  return (
    <header className={start ? k.headStart : k.head}>
      <p className={k.over}>{over}</p>
      <h2 id={id} className={k.title}>
        {title} <em>{beat}</em>
      </h2>
      {lead && <p className={k.lead}>{lead}</p>}
    </header>
  )
}
