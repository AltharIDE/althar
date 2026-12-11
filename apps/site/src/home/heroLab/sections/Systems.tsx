import { dotControls, type WindowControls } from '@althar/ui/chrome'
import { Brand, BrandMark, Icon } from '@althar/ui/foundations'
import { type KeyboardEvent, useEffect, useRef, useState } from 'react'

import { INSTALL, LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { type Asset, assetsOnce, pickAsset, useDownload } from '../../../lib/download'
import { type Os, OS_NAME, OsMark } from '../../../shared/OsMark'
import a from '../Actions.module.css'
import { COPY } from '../Title'
import y from './Systems.module.css'

/*
 * PROTOTYPE (heroLab): where the page says Althar runs on macOS, Windows and
 * Linux, now the hero's foot names only the agents. Five spots, the lab's bar
 * picking one (1 to 5). 1, Wears: the hero's window in the frame it has on
 * the reader's system, its own buttons as the app draws them there (the
 * kit's WindowButtons), and a switch on the light to see the others. 2,
 * Menu: the download button splits, its chevron opening every build and
 * Homebrew's line. 3, Under: a line under the buttons naming the systems the
 * reader isn't on, each its download. 4, Line: the hero's line ends on the
 * three, each with its mark. 5, Downloads: at the page's end, every system's
 * builds under the big button. Every link is the latest release's file, or
 * the releases page until GitHub answers.
 */

export type SystemsTake = '1' | '2' | '3' | '4' | '5'

const ORDER: readonly Os[] = ['mac', 'windows', 'linux']

/** The buttons the app's bar draws on each system: a Mac's own lights; Windows' caption buttons; on Linux, GNOME's as Ubuntu has them (main/windows/windowOptions.ts, ADR-098). */
export const CHROME: Record<Os, WindowControls> = {
  mac: dotControls,
  windows: { look: 'windows', start: [], end: ['minimize', 'maximize', 'close'] },
  linux: { look: 'gnome', tone: 'yaru', start: [], end: ['minimize', 'maximize', 'close'] },
}

/** Each system's builds in the latest release, each its file or, until GitHub answers or where it has none, the releases page. */
function useBuilds() {
  const [assets, setAssets] = useState<readonly Asset[]>([])
  useEffect(() => {
    let live = true
    void assetsOnce().then((found) => {
      if (live) setAssets(found)
    })
    return () => {
      live = false
    }
  }, [])
  const link = (os: Os, chip: 'arm' | 'x86') => pickAsset(os, chip, assets)?.browser_download_url ?? LINKS.releases
  return {
    mac: [
      { label: 'Apple silicon', href: link('mac', 'arm') },
      { label: 'Intel', href: link('mac', 'x86') },
    ],
    windows: [{ label: 'Installer, x64', href: link('windows', 'x86') }],
    linux: [{ label: 'AppImage, x64', href: link('linux', 'x86') }],
  } satisfies Record<Os, readonly { label: string; href: string }[]>
}

/* ---- 1, Wears: the switch on the light ---- */

export function Wear({ os, onPick }: { os: Os; onPick: (os: Os) => void }) {
  const onKey = (e: KeyboardEvent) => {
    const step = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0
    if (!step) return
    e.preventDefault()
    const next = ORDER[(ORDER.indexOf(os) + step + ORDER.length) % ORDER.length]!
    onPick(next)
    ;(e.currentTarget.querySelector(`[data-os="${next}"]`) as HTMLElement | null)?.focus()
  }
  return (
    <div className={y.wear}>
      <span className={y.wearSay}>Runs on</span>
      <div className={y.wearPick} role="radiogroup" aria-label="Show the window as it is on" onKeyDown={onKey}>
        {ORDER.map((id) => (
          <button
            key={id}
            type="button"
            role="radio"
            data-os={id}
            aria-checked={id === os}
            tabIndex={id === os ? 0 : -1}
            className={y.wearOne}
            onClick={() => onPick(id)}
          >
            <OsMark id={id} size={15} />
            {OS_NAME[id]}
          </button>
        ))}
      </div>
    </div>
  )
}

/* ---- 2, Menu: the download button, split ---- */

export function MenuActions() {
  const download = useDownload()
  const builds = useBuilds()
  const [open, setOpen] = useState(false)
  const [copied, setCopied] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!open) return
    const away = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false)
    }
    const esc = (e: globalThis.KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false)
    }
    document.addEventListener('pointerdown', away)
    document.addEventListener('keydown', esc)
    return () => {
      document.removeEventListener('pointerdown', away)
      document.removeEventListener('keydown', esc)
    }
  }, [open])
  const copy = () => {
    void navigator.clipboard?.writeText(INSTALL.brew)
    setCopied(true)
    window.setTimeout(() => setCopied(false), 1600)
  }
  return (
    <div className={a.actions}>
      <div ref={box} className={y.split}>
        <a className={cx(a.get, y.splitGet)} href={download.href}>
          {download.os && <OsMark id={download.os} size={16} />}
          {download.pending ? 'Download' : download.label}
        </a>
        <button
          type="button"
          className={cx(a.get, y.splitMore)}
          aria-expanded={open}
          aria-haspopup="true"
          aria-label="Every system’s download"
          onClick={() => setOpen((was) => !was)}
        >
          <Icon name="chevronD" size={16} />
        </button>
        {open && (
          <div className={y.menu}>
            {ORDER.map((os) => (
              <div key={os} className={y.menuRow}>
                <span className={y.menuOs}>
                  <OsMark id={os} size={16} />
                  {OS_NAME[os]}
                </span>
                <span className={y.menuBuilds}>
                  {builds[os].map((b) => (
                    <a key={b.label} href={b.href}>
                      {b.label}
                    </a>
                  ))}
                </span>
              </div>
            ))}
            <div className={y.brew}>
              <code>{INSTALL.brew}</code>
              <button type="button" onClick={copy}>
                {copied ? 'Copied' : 'Copy'}
              </button>
            </div>
          </div>
        )}
      </div>
      <a className={a.star} href={LINKS.repo}>
        <BrandMark brand={Brand.GitHub} size={17} />
        Star on GitHub
      </a>
    </div>
  )
}

/* ---- 3, Under: the systems the reader isn't on, under the buttons ---- */

export function Others() {
  const { os } = useDownload()
  const builds = useBuilds()
  const others = ORDER.filter((id) => id !== os)
  return (
    <p className={y.others}>
      {os ? 'Also for' : 'For'}
      {others.map((id, i) => (
        <span key={id} className={y.otherOne}>
          <a href={builds[id][0]!.href}>
            <OsMark id={id} size={14} />
            {OS_NAME[id]}
          </a>
          {i === others.length - 2 ? ' and' : i < others.length - 2 ? ',' : ''}
        </span>
      ))}
    </p>
  )
}

/* ---- 4, Line: the hero's line, ending on the three ---- */

export function SystemsLine() {
  return (
    <>
      {COPY.line.replace(/\.$/, '')}, on{' '}
      {ORDER.map((id, i) => (
        <span key={id}>
          {i === ORDER.length - 1 ? ' and ' : i > 0 ? ', ' : ''}
          <span className={y.inline}>
            <OsMark id={id} size={15} />
            {OS_NAME[id]}
          </span>
        </span>
      ))}
      .
    </>
  )
}

/* ---- 5, Downloads: every system's builds, at the page's end ---- */

export function Downloads() {
  const builds = useBuilds()
  return (
    <ul className={y.downloads} aria-label="Every system’s download">
      {ORDER.map((os) => (
        <li key={os} className={y.system}>
          <span className={y.systemName}>
            <OsMark id={os} size={22} />
            {OS_NAME[os]}
          </span>
          <span className={y.systemBuilds}>
            {builds[os].map((b) => (
              <a key={b.label} href={b.href}>
                {b.label}
                <svg aria-hidden="true" viewBox="0 0 24 24" width="14" height="14">
                  <path d="M12 4v12M6 11l6 6 6-6" />
                </svg>
              </a>
            ))}
          </span>
          {os === 'mac' && <code className={y.systemBrew}>{INSTALL.brew}</code>}
        </li>
      ))}
    </ul>
  )
}
