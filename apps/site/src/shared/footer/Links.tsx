import { Logo } from '@althar/ui/foundations'
import { LINKS } from '../../content/facts'
import { cx } from '../../lib/cx'
import { useDownload } from '../../lib/download'
import s from './Links.module.css'

/**
 * The footer's links, in short groups: Althar's own, what to read, the docs and the comparisons, each named here rather
 * than read from its content, so the footer every page carries doesn't carry the docs. The download becomes the
 * reader's own installer once known (Links).
 */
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
      { href: '/changelog', name: 'Changelog' },
      { href: '/wallpaper', name: 'Wallpaper' },
      { href: '/office-hours', name: 'Office hours' },
      { href: '/privacy', name: 'Privacy' },
    ],
  },
  {
    name: 'Docs',
    links: [
      { href: '/docs', name: 'Install' },
      { href: '/docs/agents', name: 'Agents' },
      { href: '/docs/projects', name: 'Projects' },
      { href: '/docs/coordinator', name: 'Coordinator' },
      { href: '/docs/asides', name: 'Asides' },
      { href: '/docs/tasks', name: 'Tasks' },
      { href: '/docs/ship', name: 'Ship' },
      { href: '/docs/homes', name: 'Homes' },
      { href: '/docs/workers', name: 'Workers' },
    ],
  },
  {
    name: 'Compare',
    links: [
      { href: '/compare/t3-code', name: 'Althar vs T3 Code' },
      { href: '/compare/conductor', name: 'Althar vs Conductor' },
      { href: '/compare/conductor-alternatives', name: 'Conductor alternatives' },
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
