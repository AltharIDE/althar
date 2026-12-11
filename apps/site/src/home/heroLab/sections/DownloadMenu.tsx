import { Brand, BrandMark, Icon } from '@althar/ui/foundations'
import { type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from 'react'

import { INSTALL, LINKS } from '../../../content/facts'
import { cx } from '../../../lib/cx'
import { type LatestRelease, releaseOnce, useDownload } from '../../../lib/download'
import { type Os, OS_NAME, OsMark } from '../../../shared/OsMark'
import a from '../Actions.module.css'
import m from './DownloadMenu.module.css'

/*
 * PROTOTYPE (heroLab): the hero's download, as picked (round fourteen's
 * Menu): the button for the reader's system, and beside it a chevron opening
 * every system's build. What opens, four ways, the lab's bar picking one (1
 * to 4). 1, List: a row a system, its builds as pills, Homebrew's line under
 * them. 2, Files: the release's name and day, then each file as a row, its
 * kind and size, the reader's own marked. 3, Columns: the three systems side
 * by side, each its builds. 4, Tabs: the three systems as tabs, the
 * reader's open, its builds big under them. The files, their sizes and the
 * release's name and day are the latest release's, from GitHub; until it
 * answers, each link is the releases page and nothing is said of sizes.
 */

export type MenuLook = '1' | '2' | '3' | '4'

const ORDER: readonly Os[] = ['mac', 'windows', 'linux']

/** Each system's builds, by the file each is in a release (packaging's names: Althar-0.12.1-arm64.dmg, althar_0.12.1_amd64.deb…). */
const FILES: Record<Os, readonly { name: string; kind: string; test: RegExp }[]> = {
  mac: [
    { name: 'Apple silicon', kind: '.dmg', test: /-arm64\.dmg$/ },
    { name: 'Intel', kind: '.dmg', test: /-x64\.dmg$/ },
  ],
  windows: [{ name: 'Installer, x64', kind: '.exe', test: /\.exe$/ }],
  linux: [
    { name: 'AppImage', kind: '.AppImage', test: /\.AppImage$/ },
    { name: 'Debian, Ubuntu', kind: '.deb', test: /\.deb$/ },
    { name: 'Fedora, RHEL', kind: '.rpm', test: /\.rpm$/ },
  ],
}

interface Build {
  os: Os
  name: string
  kind: string
  href: string
  size: string | null
}

const megabytes = (bytes: number | undefined) => (bytes ? `${Math.round(bytes / 1e6)} MB` : null)

/** When it came out, as a person says it: today, yesterday, 3 days ago, 2 Dec. */
function whenOut(iso: string | undefined): string | null {
  if (!iso) return null
  const day = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate())
  const out = new Date(iso)
  const days = Math.round((day(new Date()) - day(out)) / 86_400_000)
  if (days <= 0) return 'today'
  if (days === 1) return 'yesterday'
  if (days < 7) return `${days} days ago`
  return out.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })
}

/** The latest release's builds, its version and when it came out; the releases page for each until GitHub answers. */
function useRelease() {
  const [release, setRelease] = useState<LatestRelease | null>(null)
  useEffect(() => {
    let live = true
    void releaseOnce().then((r) => {
      if (live) setRelease(r)
    })
    return () => {
      live = false
    }
  }, [])
  const assets = release?.assets ?? []
  const builds = (os: Os): Build[] =>
    FILES[os].map((f) => {
      const asset = assets.find((x) => f.test.test(x.name))
      return { os, name: f.name, kind: f.kind, href: asset?.browser_download_url ?? LINKS.releases, size: megabytes(asset?.size) }
    })
  const version = release?.tag_name?.replace(/^v/, '') ?? null
  return {
    builds,
    version,
    when: whenOut(release?.published_at),
    notes: release?.tag_name ? `${LINKS.releases}/tag/${release.tag_name}` : LINKS.releases,
  }
}

type Release = ReturnType<typeof useRelease>

function Arrow() {
  return (
    <svg className={m.arrow} aria-hidden="true" viewBox="0 0 24 24" width="14" height="14">
      <path d="M12 4v12M6 11l6 6 6-6M5 20h14" />
    </svg>
  )
}

function Brew() {
  const [copied, setCopied] = useState(false)
  const copy = () => {
    void navigator.clipboard?.writeText(INSTALL.brew)
    setCopied(true)
    window.setTimeout(() => setCopied(false), 1600)
  }
  return (
    <div className={m.brew}>
      <code>{INSTALL.brew}</code>
      <button type="button" onClick={copy}>
        {copied ? 'Copied' : 'Copy'}
      </button>
    </div>
  )
}

/** The release's name and when it came out, with its notes; nothing until GitHub answers. */
function Version({ release, className }: { release: Release; className?: string }) {
  if (!release.version) return null
  return (
    <p className={cx(m.version, className)}>
      <span>
        <b>Althar {release.version}</b>
        {release.when && <> · out {release.when}</>}
      </span>
      <a href={release.notes}>What’s new</a>
    </p>
  )
}

/* ---- 1: a row a system ---- */

function List({ release }: { release: Release }) {
  return (
    <>
      {ORDER.map((os) => (
        <div key={os} className={m.listRow}>
          <span className={m.os}>
            <OsMark id={os} size={16} />
            {OS_NAME[os]}
          </span>
          <span className={m.pills}>
            {release.builds(os).map((b) => (
              <a key={b.name} href={b.href}>
                {b.name}
              </a>
            ))}
          </span>
        </div>
      ))}
      <Brew />
    </>
  )
}

/* ---- 2: the release's files ---- */

function Files({ release, mine }: { release: Release; mine: string | null }) {
  return (
    <>
      <Version release={release} className={m.versionTop} />
      <ul className={m.files}>
        {ORDER.flatMap((os) =>
          release.builds(os).map((b) => (
            <li key={b.os + b.name}>
              <a className={m.file} href={b.href}>
                <OsMark id={os} size={16} />
                <span className={m.fileName}>
                  {OS_NAME[os]}
                  <span>{b.name}</span>
                  {b.href === mine && <i className={m.yours}>Yours</i>}
                </span>
                <code className={m.kind}>{b.kind}</code>
                <span className={m.size}>{b.size}</span>
                <Arrow />
              </a>
            </li>
          )),
        )}
      </ul>
      <Brew />
    </>
  )
}

/* ---- 3: the three side by side ---- */

function Columns({ release }: { release: Release }) {
  return (
    <>
      <div className={m.columns}>
        {ORDER.map((os) => (
          <div key={os} className={m.column}>
            <span className={m.columnOs}>
              <OsMark id={os} size={26} />
              {OS_NAME[os]}
            </span>
            {release.builds(os).map((b) => (
              <a key={b.name} className={m.columnBuild} href={b.href}>
                <span>
                  {b.name}
                  <small>
                    {b.kind}
                    {b.size && ` · ${b.size}`}
                  </small>
                </span>
                <Arrow />
              </a>
            ))}
          </div>
        ))}
      </div>
      <Version release={release} className={m.versionFoot} />
    </>
  )
}

/* ---- 4: a tab a system ---- */

function Tabs({ release, start }: { release: Release; start: Os }) {
  const [os, setOs] = useState<Os>(start)
  const onKey = (e: KeyboardEvent) => {
    const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
    if (!step) return
    e.preventDefault()
    const next = ORDER[(ORDER.indexOf(os) + step + ORDER.length) % ORDER.length]!
    setOs(next)
    ;(e.currentTarget.querySelector(`[data-os="${next}"]`) as HTMLElement | null)?.focus()
  }
  return (
    <>
      <div className={m.tabs} role="tablist" aria-label="Systems" onKeyDown={onKey}>
        {ORDER.map((id) => (
          <button
            key={id}
            type="button"
            role="tab"
            data-os={id}
            aria-selected={id === os}
            tabIndex={id === os ? 0 : -1}
            className={m.tab}
            onClick={() => setOs(id)}
          >
            <OsMark id={id} size={15} />
            {OS_NAME[id]}
          </button>
        ))}
      </div>
      <div className={m.tabPanel} role="tabpanel">
        {release.builds(os).map((b) => (
          <a key={b.name} className={m.big} href={b.href}>
            <span className={m.bigName}>
              {b.name}
              <small>
                {b.kind}
                {b.size && ` · ${b.size}`}
              </small>
            </span>
            <span className={m.bigGo}>
              Download
              <Arrow />
            </span>
          </a>
        ))}
        {os === 'mac' && <Brew />}
      </div>
      <Version release={release} className={m.versionFoot} />
    </>
  )
}

/** The download for the reader's system, a chevron beside it opening every build, `look` the way it opens; Star on GitHub after them. */
export function DownloadMenu({ look }: { look: MenuLook }) {
  const download = useDownload()
  const release = useRelease()
  const [open, setOpen] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  const chevron = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    if (!open) return
    const away = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false)
    }
    const esc = (e: globalThis.KeyboardEvent) => {
      if (e.key !== 'Escape') return
      setOpen(false)
      chevron.current?.focus()
    }
    document.addEventListener('pointerdown', away)
    document.addEventListener('keydown', esc)
    return () => {
      document.removeEventListener('pointerdown', away)
      document.removeEventListener('keydown', esc)
    }
  }, [open])
  const mine = download.os ? download.href : null
  const panel: Record<MenuLook, ReactNode> = {
    '1': <List release={release} />,
    '2': <Files release={release} mine={mine} />,
    '3': <Columns release={release} />,
    '4': <Tabs release={release} start={download.os ?? 'mac'} />,
  }
  return (
    <div className={cx(a.actions, m.row)}>
      <div ref={box} className={m.split}>
        <a className={cx(a.get, m.get)} href={download.href}>
          {download.os && <OsMark id={download.os} size={16} />}
          {download.pending ? 'Download' : download.label}
        </a>
        <button
          ref={chevron}
          type="button"
          className={cx(a.get, m.more)}
          aria-expanded={open}
          aria-haspopup="true"
          aria-label="Every system’s download"
          onClick={() => setOpen((was) => !was)}
        >
          <Icon name="chevronD" size={16} />
        </button>
        {open && <div className={cx(m.menu, m[`look${look}`])}>{panel[look]}</div>}
      </div>
      <a className={a.star} href={LINKS.repo}>
        <BrandMark brand={Brand.GitHub} size={17} />
        Star on GitHub
      </a>
    </div>
  )
}
