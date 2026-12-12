import { Brand, BrandMark, Icon } from '@althar/ui/foundations'
import { useEffect, useRef, useState } from 'react'

import { INSTALL, LINKS } from '../../content/facts'
import { cx } from '../../lib/cx'
import { type LatestRelease, releaseOnce, useDownload } from '../../lib/download'
import { type Os, OS_NAME, OsMark } from '../../shared/OsMark'
import a from './Actions.module.css'
import m from './DownloadMenu.module.css'

/*
 * The hero's download: the button for the reader's system, and
 * beside it a chevron opening every system's build, a row a system, its
 * builds as pills, Homebrew's line under them. The files are the latest
 * release's, from GitHub; until it answers, each link is the releases page.
 */

const ORDER: readonly Os[] = ['mac', 'windows', 'linux']

/** Each system's builds, by the file each is in a release (packaging's names: Althar-0.12.1-arm64.dmg, althar_0.12.1_amd64.deb…). */
const FILES: Record<Os, readonly { name: string; test: RegExp }[]> = {
  mac: [
    { name: 'Apple silicon', test: /-arm64\.dmg$/ },
    { name: 'Intel', test: /-x64\.dmg$/ },
  ],
  windows: [{ name: 'Installer, x64', test: /\.exe$/ }],
  linux: [
    { name: 'AppImage', test: /\.AppImage$/ },
    { name: 'Debian, Ubuntu', test: /\.deb$/ },
    { name: 'Fedora, RHEL', test: /\.rpm$/ },
  ],
}

interface Build {
  name: string
  href: string
}

/** The latest release's builds; the releases page for each until GitHub answers. */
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
  return (os: Os): Build[] =>
    FILES[os].map((f) => ({ name: f.name, href: assets.find((x) => f.test.test(x.name))?.browser_download_url ?? LINKS.releases }))
}

type Builds = ReturnType<typeof useRelease>

/** Puts the text on the clipboard: true once it is there, false where there is none or it refuses (an insecure page, a denied permission). Exported for its tests. */
export const copyText = (text: string, clipboard: Pick<Clipboard, 'writeText'> | undefined = globalThis.navigator?.clipboard) =>
  clipboard
    ? clipboard.writeText(text).then(
        () => true,
        () => false,
      )
    : Promise.resolve(false)

const SAYS = { copy: 'Copy', copied: 'Copied', selected: 'Selected' } as const

/** Homebrew's line and its copy: it says Copied once the clipboard has it, and where the clipboard refuses, selects the line for the reader to copy. */
function Brew() {
  const [says, setSays] = useState<keyof typeof SAYS>('copy')
  const line = useRef<HTMLElement>(null)
  const back = useRef(0)
  const copy = async () => {
    const copied = await copyText(INSTALL.brew)
    if (!copied && line.current) window.getSelection()?.selectAllChildren(line.current)
    setSays(copied ? 'copied' : 'selected')
    window.clearTimeout(back.current)
    back.current = window.setTimeout(() => setSays('copy'), copied ? 1600 : 2400)
  }
  return (
    <div className={m.brew}>
      <code ref={line}>{INSTALL.brew}</code>
      <button type="button" onClick={() => void copy()}>
        {SAYS[says]}
      </button>
    </div>
  )
}

/** A row a system, its builds as pills, Homebrew's line under them. */
function List({ builds }: { builds: Builds }) {
  return (
    <>
      {ORDER.map((os) => (
        <div key={os} className={m.listRow}>
          <span className={m.os}>
            <OsMark id={os} size={16} />
            {OS_NAME[os]}
          </span>
          <span className={m.pills}>
            {builds(os).map((b) => (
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

/** The download for the reader's system, a chevron beside it opening every build; Star on GitHub after them. */
export function DownloadMenu() {
  const download = useDownload()
  const builds = useRelease()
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
  return (
    <div className={cx(a.actions, m.row)}>
      <div ref={box} className={m.split}>
        {/* The system's name drops where the side is too short for it (DownloadMenu.module.css), its mark still saying it. */}
        <a className={cx(a.get, m.get)} href={download.href} aria-label={download.os ? download.label : undefined}>
          {download.os && <OsMark id={download.os} size={16} />}
          <span>Download{download.os && <span className={m.for}> for {OS_NAME[download.os]}</span>}</span>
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
        {open && (
          <div className={m.menu}>
            <List builds={builds} />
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
