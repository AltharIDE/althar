import { Logo } from '@althar/ui/foundations'
import { LINKS } from '../../content/facts'
import { cx } from '../../lib/cx'
import { useDownload } from '../../lib/download'
import s from './Links.module.css'

/** The footer's links, in two short groups. The download becomes the reader's own installer once known (Links). */
export const GROUPS = [
  {
    name: 'Althar',
    links: [
      { href: LINKS.releases, name: 'Download' },
      { href: LINKS.repo, name: 'GitHub' },
      { href: LINKS.issues, name: 'Issues' },
    ],
  },
  {
    name: 'Read',
    links: [
      { href: '/thesis', name: 'Thesis' },
      { href: '/shifts', name: 'Shifts' },
      { href: '/changelog', name: 'Changelog' },
      { href: '/wallpaper', name: 'Wallpaper' },
      { href: '/office-hours', name: 'Office hours' },
      { href: '/privacy', name: 'Privacy' },
    ],
  },
] as const

export const YEAR = 2026

/** The mark and the name, as the footer starts. */
export function Signature({ className }: { className?: string }) {
  return (
    <a className={cx(s.signature, className)} href="#top">
      <Logo size={26} />
      <span>Althar</span>
    </a>
  )
}

/** The links, in their groups. */
export function Links({ className }: { className?: string }) {
  const download = useDownload()
  return (
    <nav className={cx(s.links, className)} aria-label="Footer">
      {GROUPS.map((group) => (
        <div key={group.name}>
          <p>{group.name}</p>
          <ul>
            {group.links.map((link) => (
              <li key={link.name}>
                {link.href === LINKS.releases ? <a href={download.href}>{download.label}</a> : <a href={link.href}>{link.name}</a>}
              </li>
            ))}
          </ul>
        </div>
      ))}
    </nav>
  )
}
