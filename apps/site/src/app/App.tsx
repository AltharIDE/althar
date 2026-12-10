import { lazy, Suspense, useEffect, type ComponentType } from 'react'

import { pageMeta, pathOf } from '../content/pages'
import { Docs } from '../docs/Docs'
import { NewHome } from '../home/heroLab/NewHome'
import { Home } from '../home/Home'
import { Pathname } from '../lib/pathname'
import { NotFound } from '../notfound/NotFound'
import { OfficeHours } from '../officeHours/OfficeHours'
import { Pair } from '../pair/Pair'
import { Privacy } from '../privacy/Privacy'
import { Shifts } from '../shifts/Shifts'
import { Wallpaper } from '../wallpaper/Wallpaper'

/* The thesis and the guides (with their Markdown compiler), the changelog (with its drawings), the comparisons and the earlier enterprise page (with its 3D scene) load only on their own paths. */
const Changelog = lazy(() => import('../changelog/Changelog').then((m) => ({ default: m.Changelog })))
const Thesis = lazy(() => import('../thesis/Thesis').then((m) => ({ default: m.Thesis })))
const Compare = lazy(() => import('../compare/Compare').then((m) => ({ default: m.Compare })))
const Post = lazy(() => import('../posts/Post').then((m) => ({ default: m.Post })))
const EnterpriseHome = lazy(() => import('../enterprise/Home').then((m) => ({ default: m.EnterpriseHome })))

const PAGES: Record<string, ComponentType> = {
  /** PROTOTYPE: the redesign (heroLab/) at the root, and the home page as it was at /next, kept out of search. */
  '/': NewHome,
  '/next': Home,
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
  /** Althar beside another tool (content/compare.ts), and the guides beside them (content/posts/). */
  '/compare/t3-code': Compare,
  '/compare/conductor-alternatives': Post,
  '/pair': Pair,
  /** The earlier, enterprise-facing page: kept for the company version, linked from nowhere. */
  '/enterprise': EnterpriseHome,
  /** The link previews, drawn for scripts/og.ts to screenshot: in development only, and not in the build. */
  ...(import.meta.env.DEV ? { '/og': lazy(() => import('../og/Og').then((m) => ({ default: m.Og }))) } : {}),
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
