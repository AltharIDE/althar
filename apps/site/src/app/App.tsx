import { lazy, Suspense, useEffect, type ComponentType } from 'react'

import { pageMeta, pathOf } from '../content/pages'
import { Docs } from '../docs/Docs'
import { Home } from '../home/Home'
import { Pathname } from '../lib/pathname'
import { NotFound } from '../notfound/NotFound'
import { OfficeHours } from '../officeHours/OfficeHours'
import { Pair } from '../pair/Pair'
import { Privacy } from '../privacy/Privacy'
import { Shifts } from '../shifts/Shifts'
import { Wallpaper } from '../wallpaper/Wallpaper'

/* The thesis (with its Markdown compiler), the changelog (with its drawings) and the earlier enterprise page (with its 3D scene) load only on their own paths. */
const Changelog = lazy(() => import('../changelog/Changelog').then((m) => ({ default: m.Changelog })))
const Thesis = lazy(() => import('../thesis/Thesis').then((m) => ({ default: m.Thesis })))
const EnterpriseHome = lazy(() => import('../enterprise/Home').then((m) => ({ default: m.EnterpriseHome })))

const PAGES: Record<string, ComponentType> = {
  '/': Home,
  '/shifts': Shifts,
  '/thesis': Thesis,
  '/wallpaper': Wallpaper,
  '/docs': Docs,
  '/docs/agents': Docs,
  '/docs/projects': Docs,
  '/docs/coordinator': Docs,
  '/docs/tasks': Docs,
  '/docs/homes': Docs,
  '/docs/workers': Docs,
  '/changelog': Changelog,
  '/office-hours': OfficeHours,
  '/privacy': Privacy,
  '/pair': Pair,
  /** The earlier, enterprise-facing page: kept for the company version, linked from nowhere. */
  '/enterprise': EnterpriseHome,
  /** The link previews, drawn for scripts/og.ts to screenshot: in development only, and not in the build. */
  ...(import.meta.env.DEV ? { '/og': lazy(() => import('../og/Og').then((m) => ({ default: m.Og }))) } : {}),
  /** A prototype, four ways to set Althar beside another tool (compare/): in development, and in a build made to show it. */
  ...(import.meta.env.DEV || import.meta.env.MODE === 'prototype'
    ? {
        '/compare/t3-code': lazy(() => import('../compare/Compare').then((m) => ({ default: m.Compare }))),
        '/compare/conductor-alternatives': lazy(() => import('../posts/Post').then((m) => ({ default: m.ConductorAlternatives }))),
      }
    : {}),
}

/** The developer page at the root, and the other pages by path. Any other path is the page that isn't there. */
export function App({ pathname }: { pathname: string }) {
  const Page = PAGES[pathOf(pathname)] ?? NotFound
  const { title } = pageMeta(pathname)
  useEffect(() => {
    document.title = title
  }, [title])
  return (
    <Pathname value={pathname}>
      <a className="skip" href="#main">
        Skip to content
      </a>
      <Suspense fallback={null}>
        <Page />
      </Suspense>
    </Pathname>
  )
}
