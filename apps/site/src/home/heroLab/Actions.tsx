import { Brand, BrandMark } from '@althar/ui/foundations'

import { LINKS } from '../../content/facts'
import { cx } from '../../lib/cx'
import { useDownload } from '../../lib/download'
import s from './Actions.module.css'

/** PROTOTYPE (heroLab): the two buttons the hero keeps. Download for the reader's system, and the repository. `shape`: pills, or squarer keys. */
export function Actions({ className, shape = 'pill' }: { className?: string; shape?: 'pill' | 'key' }) {
  const download = useDownload()
  return (
    <div className={cx(s.actions, shape === 'key' && s.key, className)}>
      <a className={s.get} href={download.href}>
        {download.pending ? 'Download' : download.label}
        <svg
          aria-hidden="true"
          width="16"
          height="16"
          viewBox="0 0 24 24"
          fill="none"
          strokeWidth="2.2"
          strokeLinecap="round"
          strokeLinejoin="round"
        >
          <path d="M12 4v12M6 11l6 6 6-6M5 20h14" />
        </svg>
      </a>
      <a className={s.star} href={LINKS.repo}>
        <BrandMark brand={Brand.GitHub} size={17} />
        Star on GitHub
      </a>
    </div>
  )
}
