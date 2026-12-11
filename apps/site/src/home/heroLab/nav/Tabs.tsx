import { Brand, BrandMark, Icon, Logo } from '@althar/ui/foundations'
import { useRef } from 'react'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { useDownload } from '../../../lib/download'
import { useHere } from '../../../lib/pathname'
import { PAGES } from '../../../shared/Nav'
import { ICONS, toned, useTone } from './Glass'
import t from './Tabs.module.css'

/*
 * PROTOTYPE (heroLab): the nav as the app's own bar along the top of its
 * window, the site as a window of Althar: a band of the app's chrome across
 * the top, the pages its tabs, each its icon and name, the one being read a
 * sheet lifted off the band as the app's tab with the window is; GitHub and
 * the download at its end as the app's buttons are. It stays as it is when
 * you read on, smoked over a dark section.
 */

export function Tabs() {
  const here = useHere()
  const box = useRef<HTMLElement>(null)
  const tone = useTone(box)
  const download = useDownload()
  return (
    <header ref={box} className={cx(toned, t.band)} data-tone={tone}>
      <div className={t.row}>
        <a className={t.mark} href="/" aria-label="Althar">
          <Logo size={18} />
          <span>Althar</span>
        </a>
        <nav className={t.tabs} aria-label="Site">
          {PAGES.map((p) => (
            <a key={p.href} className={t.tab} href={p.href} aria-current={here(p.href) ? 'page' : undefined}>
              <Icon name={ICONS[p.href] ?? 'file'} size={15} />
              {p.name}
            </a>
          ))}
        </nav>
        <a className={cx(t.tab, t.icon)} href={LINKS.repo} aria-label="GitHub">
          <BrandMark brand={Brand.GitHub} size={16} />
        </a>
        <a className={t.way} href={download.href} title={download.os ? download.label : undefined}>
          <Icon name="download" size={14} />
          Download
        </a>
      </div>
    </header>
  )
}
