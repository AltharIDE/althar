# @althar/site

The site for Althar. A Vite+ React app, styled with CSS Modules, using `@althar/ui` for the product's own marks, logo, tokens and cards.

The page at `/` is for developers who code with agents today: one app for the coding agents they already pay for, a coordinator that hands out the work, and tasks that review and fix themselves. It doesn't pitch project knowledge or talk like an enterprise. `/shifts` is the running list of what changed under those developers (new models, limits, owners and terms), each entry dated and sourced. `/thesis` is `THESIS.md`, set for reading. `/wallpaper` offers Aurora, the light the app opens in, as a wallpaper. `/docs` is the docs, a page at a time, each at its own address: installing Althar at `/docs`, and the agents Althar runs at `/docs/agents`. `/enterprise` keeps the earlier page (the building site in 3D) for the later company version; nothing links to it.

Every page is prerendered: it reads before any JavaScript runs, and crawlers that run none (most AI ones) see its words. Then the browser hydrates it. The copy will change.

## Run

From the repository root, run `bun install`. Then run these from `apps/site`:

| Command | Purpose |
| --- | --- |
| `bun run dev` | Development server at `http://localhost:5320` |
| `bun run build` | Production build into `dist/`: the client, the renderer, then `scripts/prerender.ts` |
| `bun run preview` | Serve the build at `http://localhost:4320` |
| `bun run check` | Format, lint and TypeScript checks |
| `bun run test` | Unit tests (`tests/`) |
| `bun run test:coverage` | The same with the coverage gate (`vite.config.ts`), which `site.yml` runs |
| `node tests/downloadBrowser.mjs http://localhost:5320` | With the dev server running, checks all three Download links against mocked browser systems and API failures; screenshots go in `test-results/` |
| `bun run og` | Draw the link-preview images into `public/og/` |
| `bun run screens` | Make the homepage gallery's pictures from the brand pack's screenshots |

`?t=6.5` in the address holds every timeline on the page at that second, for looking at one frame. The coordinator's plan card keeps its own clock, as it does in the app.

## Deploying

`dist/` is static. Each page is its own HTML file, rendered with its words: `index.html` for the developer page, then `shifts.html`, `thesis.html`, `wallpaper.html`, `docs.html` and `enterprise.html`. Cloudflare serves each at its path with no trailing slash (`/shifts`), and redirects `/shifts/` and `/shifts.html` there. `404.html` is served, with a 404, for any address that isn't a page or a file. Beside them are the wallpapers' files in `wallpaper/`, and `assets/`.

Each page's HTML carries its own title, description, canonical address, link-preview tags and structured data (schema.org JSON-LD), from `src/content/pages.ts` and `src/lib/structured.ts`. `/pair` and `/enterprise` are marked `noindex` and left out of the sitemap and `llms.txt`. The enterprise page is a 3D scene, so it isn't prerendered; it opens in the browser as before.

For crawlers, the build also writes:

- `robots.txt`: every crawler may read everything, search engines and AI crawlers alike, for search, for answers and for training (`Content-Signal: search=yes, ai-input=yes, ai-train=yes`). It points at the sitemap and `llms.txt`.
- `sitemap.xml`: the pages kept in search.
- `llms.txt`: what Althar is, the pages, and where the docs are (`/docs`, and the README for what they don't cover yet), for AI assistants.
- `shifts.md` and `thesis.md`: the shifts as a list with their sources, and `THESIS.md` as it is.

Addresses are absolute, on `https://althar.ai` (`SITE` in `src/content/facts.ts`). `SITE_URL`, set as a build variable, serves the site from another origin, such as a staging domain.

On Cloudflare (Workers Builds), connected to this repository:

| Setting | Value |
| --- | --- |
| Root directory | `apps/site` |
| Build command | `bun install --frozen-lockfile && bun run build` |
| Deploy command | `npx wrangler deploy` (the default) |

From a machine logged in with `bunx wrangler login`, `bun run deploy` builds and deploys the same way.

Althar Cloud's sign-in pages (`/sign-in`, `/auth/…`, `/device`, `/server`, `/passkeys` and the rest) are at althar.ai too, drawn by the cloud's control plane. The Worker passes their paths on to it, where the `CONTROL_PLANE` var says it is (`worker/controlPlane.ts`); until it's set, they are this site's, which has nothing there.

## Counting visits

PostHog counts visits to althar.ai, in the project the desktop app's usage data goes to (`src/lib/analytics.ts`): `$pageview` and `$pageleave`, `download_clicked` (`file`, `os`, `version`) and `github_clicked` (`to`). It runs in PostHog's cookieless mode, so **Enable cookieless tracking** has to be on in the project's web analytics settings, or PostHog drops every event. Nothing is sent from another host (development, previews, forks), from `/pair`, or by a browser that sends Do Not Track or Global Privacy Control. Crawlers that run no scripts aren't seen; Cloudflare's dashboard counts those.

To see which post or channel brings people, tag the links you share: `https://althar.ai/?utm_source=reddit&utm_medium=social&utm_campaign=launch`. Of an address's query only the `utm_` tags are kept.

What is sent is what `/privacy` says is sent: change both together.

## Where things live

`src/` holds the two entries, `main.tsx` and `entryServer.tsx`, and the rest in folders by page and by what pages share; [structure.js](structure.js) names each. Beside those below, `changelog/` (the changelog and its takes), `notfound/`, `officeHours/`, `pair/` and `privacy/` each hold a page, and `styles/` the CSS every page starts from.

- `src/app/`: `App.tsx`, the pages by path, and `env.d.ts`, the values the build defines. Any other path is the page that isn't there (`notfound/`). The thesis and the enterprise page load only on their own paths.
- `src/main.tsx` hydrates a prerendered page, or renders one in development. `src/entryServer.tsx` is what `scripts/prerender.ts` renders each page with.
- `src/home/`: the developer page, a folder a section.
  - `Home.tsx`: the page, top to bottom: the first screen, then eight sections, each under a numbered rule (`rules/Rules.tsx`: a hairline across the page with its number and name, and the page's two side rails), then the end and the footer. `Home.module.css` holds what the sections share: the column (`.wrap`), a section's title, its line and its head.
  - `hero/`: the first screen. The headline and the line beside it (`Title.tsx`), the download for the reader's system with a chevron opening every system's build (`DownloadMenu.tsx`), and the app live in Aurora's light (`Stage.tsx`, `Screen.tsx`), turning through what a role sees, chosen from the sentence under it (`Roles.tsx`), with the agents it runs drifting by at its foot (`Foot.tsx`).
  - `canvas/` (design: a wall of boards round the heading, pushed as cards on a desk), `features/` (the grid of what's looked after around the work), `phone/` (Althar in your pocket), `review/` (a change reviewed by another lab, drawn), `community/` (what was asked on Discord and the release it shipped in, from `content/changelog.ts`), `connections/` (the agents, code hosts and trackers it works with), `reach/` (round a Mac's notch, or in Windows' and Linux's tray, as the reader's system has it), `gallery/` (the app's screens in a row, opened larger) and `end/` (the download again, in the light).
  - `altitude/`: the pill at the window's corner, falling in kilometres from the hero to the end as the page scrolls; each section names its height (`KM`).
  - `bodies/`: the app as the sections draw it, its windows, screens and pictures (`bodies/kit/`, `bodies/desktop/`).
  - `tests/home/home.test.tsx` checks the page as it's prerendered: the headline and the download first, each section under its rule in order, the altitude falling, a Mac's before any script, and each community answer true to the changelog and the roadmap.
- `src/wallpaper/`: the wallpaper page: Aurora, the launch's light held still, in light and dark, each with the phone's beside it and its files to download. The footer links to it.
- `src/shifts/`: the shifts page (`Shifts.tsx`) and the ordering and grouping both pages use (`group.ts`).
- `src/docs/`: the docs, a page at each address under `/docs`, each prerendered (`/docs/agents` as `docs/agents.html`): every page in a contents column down the left, the page, and its sections down the right, the one being read marked as it scrolls, and the pages either side at its foot (`Docs.tsx`); narrower than a tablet, the contents open from a bar under the nav. `Blocks.tsx` sets a page's blocks: paragraphs, steps, a note, a command in a terminal, a card for each system and each agent, and a framed screen from the brand pack (`pictures/`, WebP copies of `brand/export/screenshots/framed`). What the docs say is `src/content/docs.ts`; a new page is a page there, in its group, with its meta in `pages.ts` and its route in `app/App.tsx`.
- `src/shared/`: the developer pages' bar (`Bar.tsx`), their cobalt end with the wordmark (`Close.tsx`), the agents' marks (`AgentMark.tsx`), and the footer (`footer/`): the words over an engraved landscape, a picture made once in the page's two inks (`footer/engraving/`, AVIF and WebP, a narrow crop around the altar for phones) with the altar's light drawn moving over it (`engrave.ts`). `Masthead.tsx` and `Sheet.tsx` belong to the enterprise page and the thesis.
- `src/enterprise/`: the earlier page, unchanged: the 3D site in `scene/`, and its body.
- `src/thesis/`: the thesis. `prose.tsx` compiles `THESIS.md` with `marked` into the site's own elements, with no HTML passed through. Edit `THESIS.md`, not the page.
- `src/content/`: what the site says. `home.ts` is the words the link-preview cards and the comparisons' end share, `agents.ts` the agents Althar runs and how they sign in, `shifts.ts` the shifts with their sources, `pages.ts` each page's title and description, and `facts.ts` the links and install lines. The enterprise page's content is `kestrel.ts`, `site.ts` and `sheet.ts`. Change the facts here, not in a component.
- `src/lib/`: `motion.ts` (the timeline player and easing), `useCurrent.ts` (which part is on screen), `meta.ts` (writes a page's meta into its HTML at build), `structured.ts` (each page's schema.org data), `crawl.ts` (robots.txt, the sitemap, llms.txt, the shifts as Markdown), `browser.ts` and `pathname.ts`, `cx.ts`.
  - `browser.ts` holds the hooks for what only the browser knows: the window's width (`useMedia`), the address's `#fragment`, reduced motion (`useStill`), today. They answer as the build did while the page hydrates, then as the browser does, so the first render matches the prerendered HTML. Read the window through them during a render, never directly; reading it in an effect is fine.
  - `download.ts` is `useDownload()`, what every Download link (the nav's, the footer's, the end of the page) points at: the latest published release's installer for the reader's system, from GitHub's API, asked once per page. A phone, an unknown system or chip, a system with no build yet (Windows) or an API that doesn't answer gets the releases page; so do the prerender and the first render. `?platform=mac|windows|linux` tries each by hand. `pickAsset` chooses the file, and `tests/lib/download.test.ts` checks it, the system detection (an iPad asking for desktop sites says it is a Mac) and the lookup's fallbacks against a stubbed API.
- `/wallpaper/<file>.jpg`: the wallpapers, which are the brand pack's (`brand/export/wallpaper`). They aren't kept here: `vite.config.ts` serves them from there in development and copies them into `dist/wallpaper/` in the build. Draw them with `bun --filter @althar/brand export:wallpapers`, then copy its `aurora-card.png` to `public/og/wallpaper.png`. `tests/content/wallpaper.test.ts` fails if the page links a file the pack doesn't have, or if the card differs.
- `src/og/`: the link-preview cards: the orrery (`og/orrery/Orrery.tsx`, the first screen the page had before, checked by `tests/og/orrery/orrery.test.tsx`) held at one moment, drawn a little larger so it carries at a feed's size, and under it the first screen's band with the card's words. `cards.tsx` holds each card's words. In development, `/og?page=home` shows one card on its own, and `/og` shows them all; the route isn't in the build.
- `src/home/bodies/desktop/screens/`: the homepage gallery's pictures (`Gallery.tsx`), WebP copies of the brand pack's screenshots (`brand/export/screenshots`), named in `list.ts`: each framed one at the strip's height and twice it, and each window alone at 1× and 2×, opened whole, with their sizes in `sizes.json`. `bun run screens` makes them; run it after the pack's screenshots are taken again (`bun --filter @althar/brand export:screenshots`). `tests/home/bodies/desktop/screens/gallery.test.tsx` fails if a listed screen has no pictures.
- `public/og/`: the link-preview images, 1200×630. `bun run og` draws `home.jpg`, `shifts.jpg`, `changelog.jpg` and `thesis.jpg` from `src/og/` (at twice the size, scaled down, as JPEGs, which keep the sky smooth); run it after changing a card's words, or the first screen's drawing. `/docs` and `/enterprise` use the home card; `wallpaper.png` is the brand pack's.

The developer page's earlier drafts are in `althar-designs/althar-dev/`. The enterprise page's earlier concepts are archived in `althar-designs/prototypes/_archive/landing-concepts-2026-09-29/`.

## Before this ships

- Bring Gemini back into the headline, the cards and `agents.ts` once Althar runs it (it isn't in the agent registry yet).
- Check every shift against its source, and swap secondary sources for the company's own post where there is one (see the note at the top of `content/shifts.ts`).
- Replace the placeholder in `facts.ts`: the clone URL. The Homebrew command is the tap's (`apps/desktop/README.md`, "The Homebrew tap").
- Re-check that Claude plans may still be used through third-party apps; the page's first claim depends on it.
- Split the main bundle further; most of it is `@althar/ui`.
- Put real messages from the Discord in the community section, with leave to quote them: its names and days stand in for them (`home/community/Community.tsx`).
- Draw the link-preview card from the page's first screen, not the orrery it had before.

## Checking social previews

`bun run build` tests every generated page (including 404) for an absolute
OG image, a large Twitter card, and matching explicit Twitter title,
description and image. This runs before either a local deploy or a Workers
Build can publish artifacts. `bun run deploy` uses that full build.

For Workers Builds keep the root directory `apps/site`, the build command
`bun install --frozen-lockfile && bun run build`, the production deploy command
`npx wrangler deploy`, and the non-production deploy command
`npx wrangler preview`. A dashboard command of `vp build` skips prerendering;
the dashboard setting must be corrected there, independently of this script.
