import type { CaptureResult, PostHogConfig } from 'posthog-js'

import { LINKS, SITE } from '../content/facts'
import type { Os } from '../shared/OsMark'

/*
 * The site's visits, counted by PostHog in the project the app's usage data
 * goes to: pages opened and left, and presses on a download or on GitHub,
 * with where each visit came from. Nothing is kept in the browser, no cookie
 * and no storage: PostHog tells visitors apart by a hash it makes on its
 * servers and changes each day (its cookieless mode, which has to be on in
 * the project's settings too, or it drops what is sent). Only althar.ai
 * counts, so development, previews and forks send nothing, and nor does a
 * browser that asks not to be tracked. What this sends is what the privacy
 * page says it does (privacy/Privacy.tsx): change both together.
 */

/** The project's key, public by design: it can only send events, and every page that counts carries it. */
const KEY = 'phc_zH8KvKibQtkr2e2bhYUtMP7oh7NEsRyMznNoLkhWzFhn'
const HOST = 'https://us.i.posthog.com'

/** A press worth counting, as it is sent. */
export type Press =
  | { event: 'download_clicked'; properties: { file: string; os: Os | null; version: string | null } }
  | { event: 'github_clicked'; properties: { to: string } }

const FILE_OS: readonly [RegExp, Os][] = [
  [/\.dmg$/, 'mac'],
  [/\.exe$/, 'windows'],
  [/\.(AppImage|deb|rpm)$/, 'linux'],
]

/**
 * What following a link counts as, or null for one that isn't counted. A release's file is a download, and so is the
 * releases page, which a download link is until GitHub answers (lib/download.ts); anything else of Althar's on GitHub
 * is a press on GitHub, named by its path under the organization.
 */
export function pressOf(href: string): Press | null {
  const at = href.split(/[?#]/)[0]!.replace(/\/$/, '')
  if (at === LINKS.releases || at === `${LINKS.releases}/latest`)
    return { event: 'download_clicked', properties: { file: 'releases page', os: null, version: null } }
  const [, version, file] = at.startsWith(`${LINKS.releases}/`) ? (/\/releases\/download\/([^/]+)\/([^/]+)$/.exec(at) ?? []) : []
  if (version && file)
    return { event: 'download_clicked', properties: { file, version, os: FILE_OS.find(([test]) => test.test(file))?.[1] ?? null } }
  if (at === LINKS.org || at.startsWith(`${LINKS.org}/`))
    return { event: 'github_clicked', properties: { to: at.slice(LINKS.org.length + 1) || 'organization' } }
  return null
}

/** Whether this page counts: on the site itself, never the pairing page, whose address holds a code, and never where the browser asks not to be tracked. */
export function counts(
  { hostname, pathname }: Pick<Location, 'hostname' | 'pathname'>,
  asks: { doNotTrack?: string | null; globalPrivacyControl?: boolean },
) {
  return (
    hostname === new URL(SITE).hostname && !pathname.startsWith('/pair') && asks.doNotTrack !== '1' && asks.globalPrivacyControl !== true
  )
}

/** An address without its #fragment, and of its query only the campaign tags (utm_source and the rest). */
export function plainUrl(address: string) {
  if (!/^https?:\/\//.test(address) || !URL.canParse(address)) return address
  const url = new URL(address)
  url.hash = ''
  for (const key of [...url.searchParams.keys()]) if (!key.startsWith('utm_')) url.searchParams.delete(key)
  return url.href
}

/** An event with every address in it made plain, just before it goes. */
export function plainEvent(event: CaptureResult | null): CaptureResult | null {
  if (!event) return null
  const properties = Object.fromEntries(Object.entries(event.properties).map(([k, v]) => [k, typeof v === 'string' ? plainUrl(v) : v]))
  return { ...event, properties }
}

/** Pages opened and left, and nothing else on its own: no recording, no reading of clicks, errors or flags, and no script beyond this one. */
const CONFIG = {
  api_host: HOST,
  defaults: '2026-08-30',
  cookieless_mode: 'always',
  person_profiles: 'never',
  before_send: plainEvent,
  /* An ad's click id (gclid, fbclid) names one person's click: only that there was one is sent. */
  mask_personal_data_properties: true,
  capture_pageview: true,
  capture_pageleave: true,
  autocapture: false,
  rageclick: false,
  capture_dead_clicks: false,
  capture_exceptions: false,
  capture_heatmaps: false,
  capture_performance: false,
  disable_session_recording: true,
  disable_surveys: true,
  disable_external_dependency_loading: true,
  advanced_disable_flags: true,
} satisfies Partial<PostHogConfig>

/** Starts counting, once the page is drawn; the SDK is a file of its own, so a page that doesn't count never loads it. */
export function startAnalytics() {
  if (!counts(window.location, navigator as Navigator & { globalPrivacyControl?: boolean })) return
  const sdk = import('posthog-js/dist/module.slim.no-external').then(({ default: posthog }) => {
    posthog.init(KEY, CONFIG)
    return posthog
  })
  // Blocked or offline: the page is as it was, uncounted.
  sdk.catch(() => undefined)
  const pressed = (e: MouseEvent) => {
    // The middle button opens a link too; the right one only its menu.
    if (e.type === 'auxclick' && e.button !== 1) return
    const link = e.target instanceof Element ? e.target.closest('a') : null
    const press = link && pressOf(link.href)
    // By beacon: the press may be leaving the page.
    if (press)
      sdk.then(
        (posthog) => posthog.capture(press.event, press.properties, { transport: 'sendBeacon', send_instantly: true }),
        () => undefined,
      )
  }
  document.addEventListener('click', pressed, true)
  document.addEventListener('auxclick', pressed, true)
}
