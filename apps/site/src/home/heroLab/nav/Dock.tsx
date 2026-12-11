import { Brand, BrandMark, Icon, Logo } from '@althar/ui/foundations'
import { useRef } from 'react'

import { LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { useDownload } from '../../../lib/download'
import { useHere } from '../../../lib/pathname'
import { PAGES } from '../../../shared/Nav'
import { Glass, ICONS, toned, useTone } from './Glass'
import d from './Dock.module.css'

/*
 * PROTOTYPE (heroLab): the nav as a dock, a capsule of the lens's glass
 * resting over the window's foot, where the thumb and the eye end up, and
 * nothing across the top of the page: the mark, the pages, each its icon and
 * name, the one being read lifted, GitHub and the download. On a phone, the
 * pages as the tabs along an app's foot, each its icon over its name.
 */

export function Dock() {
  const here = useHere()
  const box = useRef<HTMLElement>(null)
  const tone = useTone(box)
  const download = useDownload()
  return (
    <nav ref={box} className={cx(toned, d.dock)} data-tone={tone} aria-label="Site">
      <Glass />
      <a className={d.mark} href="/" aria-label="Althar">
        <Logo size={19} />
      </a>
      <span className={d.rule} aria-hidden="true" />
      {PAGES.map((p) => (
        <a key={p.href} className={d.page} href={p.href} aria-current={here(p.href) ? 'page' : undefined}>
          <Icon name={ICONS[p.href] ?? 'file'} size={16} />
          <span>{p.name}</span>
        </a>
      ))}
      <span className={d.rule} aria-hidden="true" />
      <a className={cx(d.page, d.github)} href={LINKS.repo} aria-label="GitHub">
        <BrandMark brand={Brand.GitHub} size={16} />
      </a>
      <a className={d.way} href={download.href} aria-label="Download" title={download.os ? download.label : undefined}>
        <Icon name="download" size={15} />
        <span>Download</span>
      </a>
    </nav>
  )
}
