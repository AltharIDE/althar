import k from './Head.module.css'

/* PROTOTYPE (heroLab): a take's head: what's over it, its title (its beat in the italic), and a line. */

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
