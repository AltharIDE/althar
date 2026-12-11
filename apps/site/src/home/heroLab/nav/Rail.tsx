import { Brand, BrandMark, Icon, Logo } from '@althar/ui/foundations'
import { useRef } from 'react'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { useDownload } from '../../../lib/download'
import { useHere } from '../../../lib/pathname'
import { PAGES } from '../../../shared/Nav'
import { Glass, ICONS, toned, useTone } from './Glass'
import r from './Rail.module.css'

/*
 * PROTOTYPE (heroLab): the nav as the app's rail, a narrow column of glass
 * down from the window's top left corner, in the page's margin: the mark,
 * the pages as icons, the one being read lifted with a point of cobalt at
 * the rail's edge, GitHub and the download; pointed at or tabbed to, each
 * names itself beside the rail. Nothing across the top of the page.
 */

export function Rail() {
  const here = useHere()
  const box = useRef<HTMLDivElement>(null)
  const tone = useTone(box)
  const download = useDownload()
  return (
    <div ref={box} className={cx(toned, r.rail)} data-tone={tone}>
      <Glass />
      <a className={r.mark} href="/" aria-label="Althar">
        <Logo size={20} />
      </a>
      <nav className={r.pages} aria-label="Site">
        {PAGES.map((p) => (
          <a key={p.href} className={r.item} href={p.href} aria-current={here(p.href) ? 'page' : undefined}>
            <Icon name={ICONS[p.href] ?? 'file'} size={18} />
            <span className={r.tip}>{p.name}</span>
          </a>
        ))}
      </nav>
      <span className={r.rule} aria-hidden="true" />
      <a className={r.item} href={LINKS.repo}>
        <BrandMark brand={Brand.GitHub} size={17} />
        <span className={r.tip}>GitHub</span>
      </a>
      <a className={cx(r.item, r.way)} href={download.href}>
        <Icon name="download" size={17} />
        <span className={r.tip}>{download.label}</span>
      </a>
    </div>
  )
}
