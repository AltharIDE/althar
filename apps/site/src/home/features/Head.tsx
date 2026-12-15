import k from './Head.module.css'

/* A section's head: its title, its beat in the italic, and a line. */

export function Head({ id, title, beat, lead, start }: { id: string; title: string; beat: string; lead?: string; start?: boolean }) {
  return (
    <header className={start ? k.headStart : k.head}>
      <h2 id={id} className={k.title}>
        {title} <em>{beat}</em>
      </h2>
      {lead && <p className={k.lead}>{lead}</p>}
    </header>
  )
}
