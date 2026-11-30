import { lazy, Suspense, useEffect, type ComponentType } from 'react'

import { pageMeta, pathOf } from './content/pages'
import { Docs } from './docs/Docs'
import { Home } from './home/Home'
import { Pathname } from './lib/pathname'
import { NotFound } from './notfound/NotFound'
import { OfficeHours } from './office-hours/OfficeHours'
import { Pair } from './pair/Pair'
import { Privacy } from './privacy/Privacy'
import { Shifts } from './shifts/Shifts'
import { Wallpaper } from './wallpaper/Wallpaper'

/* The thesis (with its Markdown compiler), the changelog (with its drawings) and the earlier enterprise page (with its 3D scene) load only on their own paths. */
const Changelog = lazy(() => import('./changelog/Changelog').then((m) => ({ default: m.Changelog })))
const Thesis = lazy(() => import('./thesis/Thesis').then((m) => ({ default: m.Thesis })))
const EnterpriseHome = lazy(() => import('./enterprise/Home').then((m) => ({ default: m.EnterpriseHome })))

const PAGES: Record<string, ComponentType> = {
  '/': Home,
  '/shifts': Shifts,
  '/thesis': Thesis,
  '/wallpaper': Wallpaper,
  '/docs': Docs,
  '/changelog': Changelog,
  '/office-hours': OfficeHours,
  '/privacy': Privacy,
  '/pair': Pair,
  /** The earlier, enterprise-facing page: kept for the company version, linked from nowhere. */
  '/enterprise': EnterpriseHome,
  /** The link previews, drawn for scripts/og.ts to screenshot: in development only, and not in the build. */
  ...(import.meta.env.DEV ? { '/og': lazy(() => import('./og/Og').then((m) => ({ default: m.Og }))) } : {}),
  /** Directions for the docs, a prototype: in development only, and not in the build. Delete it once one is picked. */
  ...(import.meta.env.DEV
    ? { '/docs-directions': lazy(() => import('./docs/directions/Directions').then((m) => ({ default: m.Directions }))) }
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
