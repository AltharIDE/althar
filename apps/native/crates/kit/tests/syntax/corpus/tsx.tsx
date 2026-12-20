import { useState, type ReactNode } from 'react'

import styles from './Card.module.css'

interface CardProps {
  title: string
  /** What it holds. */
  children?: ReactNode
  onOpen?: (id: string) => void
}

export function Card({ title, children, onOpen }: CardProps) {
  const [open, setOpen] = useState(false)
  const label = open ? 'Close' : 'Open'
  return (
    <section className={styles.card} data-open={open || undefined} aria-label={title}>
      <h2 className={styles.title}>{title}</h2>
      {open && <div className={styles.body}>{children}</div>}
      <button type="button" onClick={() => { setOpen(!open); onOpen?.(title) }} disabled={false}>
        {label} — “quoted” &amp; more
      </button>
      <>
        <Foo.Bar<string> value="x" />
      </>
    </section>
  )
}

export default Card
