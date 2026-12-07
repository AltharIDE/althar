import '@fontsource-variable/instrument-sans'
import '@fontsource/instrument-serif/400-italic.css'

import { Brand, BrandMark, Logo } from '@althar/ui/foundations'
import type { Token, Tokens } from 'marked'

import { COMPARISONS, type Entry, type Post as PostData, postBySlug, POSTS, type Section } from '../content/posts'
import { cx } from '../lib/cx'
import { SiteNav } from '../shared/Bar'
import { Footer } from '../shared/footer/Footer'
import { Night, night as n, Readout, Window } from '../shared/night/Night'
import p from '../compare/Compare.module.css'
import { End } from '../compare/Pick'
import t from '../thesis/Thesis.module.css'
import { block, inline, plain } from '../thesis/prose'
import s from './Post.module.css'

/*
 * A post, drawn from its Markdown (content/posts.ts): the night window the
 * site's other pages open on, with the day its facts were checked and how
 * long it takes to read; then the post on paper in the thesis's reading
 * column, set as the thesis sets its prose. Who wrote it comes first, and
 * that Althar is one of the tools it names. A section that lists tools
 * gives each its mark and, where there is one, the page that sets it
 * beside Althar; a section of questions sets them as questions. It ends on
 * the download and the other comparisons.
 */

/** A day as the page says it: 7 Dec 2026 in the window, 7 December 2026 in a sentence. */
const dated = (iso: string, long = false) =>
  new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: long ? 'long' : 'short', year: 'numeric', timeZone: 'UTC' }).format(
    new Date(`${iso}T00:00:00Z`),
  )

/** The tools the kit draws a mark for, by the name an entry is titled with. */
const MARKS: Record<string, Brand> = { Conductor: Brand.Conductor, Orca: Brand.Orca, 'T3 Code': Brand.T3Code, Paradev: Brand.Paradev }

/** A tool's mark, by its name as an entry is titled: Althar's, the kit's, or its first letter on a tile. */
function ToolMark({ name, size = 22 }: { name: string; size?: number }) {
  if (name === 'Althar') return <Logo size={size} />
  const brand = MARKS[name]
  if (brand) return <BrandMark brand={brand} size={size} />
  return (
    <span className={s.tile} style={{ width: size, height: size, fontSize: size }} aria-hidden="true">
      {name.slice(0, 1)}
    </span>
  )
}

/** An item's words when it opens on a bold label ("**Price:** Free"): the label, and what follows it. */
function labelled(item: Tokens.ListItem): { label: string; rest: Token[] } | null {
  const text = item.tokens[0]
  if (item.tokens.length !== 1 || text?.type !== 'text' || !('tokens' in text) || !text.tokens) return null
  const [first, ...rest] = text.tokens
  if (first?.type !== 'strong') return null
  const [lead, ...after] = rest
  const trimmed =
    lead?.type === 'text' ? [{ ...lead, raw: lead.raw.trimStart(), text: (lead as Tokens.Text).text.trimStart() }, ...after] : rest
  return { label: plain(first).replace(/:\s*$/, ''), rest: trimmed }
}

/** A list of labelled facts, as a tidy list of them: each label in a column of its own, its value beside it. */
function Facts({ list, k }: { list: Tokens.List; k: string }) {
  return (
    <dl className={s.facts}>
      {list.items.map((item, i) => {
        const fact = labelled(item)
        return (
          <div key={`${k}-${i}`}>
            <dt>{fact?.label}</dt>
            <dd>{inline(fact?.rest, `${k}-${i}`)}</dd>
          </div>
        )
      })}
    </dl>
  )
}

const isFacts = (token: Token): token is Tokens.List =>
  token.type === 'list' && !(token as Tokens.List).ordered && (token as Tokens.List).items.every((item) => labelled(item) !== null)

/** The section's body, each token as the thesis draws it; a table may take more of the width than the column, and a list of labelled facts is set as one. */
function Blocks({ tokens, k, facts = false }: { tokens: readonly Token[]; k: string; facts?: boolean }) {
  return tokens.map((token, i) => {
    if (token.type === 'table')
      return (
        <div key={`${k}${i}`} className={s.wide}>
          {block(token, `${k}${i}`)}
        </div>
      )
    if (facts && isFacts(token)) return <Facts key={`${k}${i}`} list={token} k={`${k}${i}`} />
    return block(token, `${k}${i}`)
  })
}

const isTools = (section: Section) => section.entries.some((e) => e.title === 'Althar')
const isQuestions = (section: Section) => /question/i.test(section.title)
const isSources = (section: Section) => /^sources$/i.test(section.title)

function Tool({ entry }: { entry: Entry }) {
  const versus = COMPARISONS[entry.title]
  return (
    <section id={entry.id} className={s.tool} aria-labelledby={`${entry.id}-h`}>
      <div className={s.toolHead}>
        <h3 id={`${entry.id}-h`} className={s.toolName}>
          <ToolMark name={entry.title} />
          <span>{entry.title}</span>
          {entry.title === 'Althar' && <span className={s.ours}>Ours</span>}
        </h3>
        {versus && (
          <a className={s.versus} href={versus}>
            Althar vs {entry.title}
          </a>
        )}
      </div>
      <Blocks tokens={entry.body} k={entry.id} facts />
    </section>
  )
}

function Question({ entry }: { entry: Entry }) {
  return (
    <div className={s.question}>
      <h3 id={entry.id} className={s.ask}>
        {entry.title}
      </h3>
      <Blocks tokens={entry.body} k={entry.id} />
    </div>
  )
}

function Body({ post }: { post: PostData }) {
  return (
    <article className={cx(t.article, s.article)}>
      <p className={s.byline}>
        <Logo size={16} />
        <span>
          By the people who make Althar, one of the tools in it. Each tool’s facts are from its own site and docs, checked on{' '}
          {dated(post.updated, true)}.
        </span>
      </p>

      <nav className={s.contents} aria-label="In this guide">
        <p className={p.label}>In this guide</p>
        <ol>
          {post.sections.map((section, i) => (
            <li key={section.id}>
              <a href={`#${section.id}`}>
                <span>{String(i + 1).padStart(2, '0')}</span>
                {section.title}
              </a>
            </li>
          ))}
        </ol>
      </nav>

      <div className={s.intro}>
        <Blocks tokens={post.intro} k="intro" />
      </div>

      {post.sections.map((section, i) => (
        <section
          key={section.id}
          id={section.id}
          className={cx(s.part, isSources(section) && s.sources)}
          aria-labelledby={`${section.id}-h`}
        >
          <h2 id={`${section.id}-h`} className={s.h2}>
            <span className={s.no}>{String(i + 1).padStart(2, '0')}</span>
            {section.title}
          </h2>
          <Blocks tokens={section.body} k={section.id} />
          {isTools(section) && section.entries.map((entry) => <Tool key={entry.id} entry={entry} />)}
          {isQuestions(section) && section.entries.map((entry) => <Question key={entry.id} entry={entry} />)}
          {!isTools(section) &&
            !isQuestions(section) &&
            section.entries.map((entry) => (
              <div key={entry.id}>
                <h3 id={entry.id} className={t.h3}>
                  {entry.title}
                </h3>
                <Blocks tokens={entry.body} k={entry.id} />
              </div>
            ))}
        </section>
      ))}
    </article>
  )
}

/** The other comparisons and posts, as the page's way on. */
function More({ post }: { post: PostData }) {
  const ways = [
    ...Object.entries(COMPARISONS).map(([name, href]) => ({ href, name: `Althar vs ${name}`, note: 'Every fact, side by side' })),
    ...POSTS.filter((other) => other.slug !== post.slug).map((other) => ({
      href: `/compare/${other.slug}`,
      name: other.title,
      note: other.topic,
    })),
  ]
  if (ways.length === 0) return null
  return (
    <nav className={cx(s.sheet, s.more)} aria-labelledby="more-h">
      <h2 id="more-h" className={p.label}>
        More comparisons
      </h2>
      <ul>
        {ways.map((way) => (
          <li key={way.href}>
            <a href={way.href}>
              <b>{way.name}</b>
              <span>{way.note}</span>
            </a>
          </li>
        ))}
      </ul>
    </nav>
  )
}

export function Post({ slug }: { slug: string }) {
  const post = postBySlug(slug)
  if (!post) return null
  const tools = post.sections.find(isTools)?.entries.length
  return (
    <div className={cx(p.page, s.page)}>
      <SiteNav />

      <main id="main" tabIndex={-1}>
        <Night head>
          <Window
            className={s.window}
            deck={
              <>
                <Readout label="Checked" href="#main">
                  <b>{dated(post.updated)}</b>
                </Readout>
                <Readout label="Reading" href={`#${post.sections[0]?.id ?? 'main'}`} at="mid">
                  <b>{post.minutes} min</b>
                </Readout>
                <Readout label={tools ? 'Tools' : 'Sections'} href={`#${post.sections.find(isTools)?.id ?? 'main'}`} at="end">
                  <b>{tools ?? post.sections.length}</b>
                </Readout>
              </>
            }
          >
            <div className={n.head}>
              <p className={n.over}>
                <span className={n.overLit}>{post.topic}</span>
                <span>A guide from Althar</span>
              </p>
              <h1 className={n.headline}>{post.title}</h1>
              <p className={n.why}>{post.description}</p>
            </div>
          </Window>
        </Night>

        <div className={s.sheet}>
          <Body post={post} />
        </div>

        <More post={post} />
        <section className={cx(p.wrap, s.end)}>
          <End />
        </section>
      </main>

      <Footer />
    </div>
  )
}

/** The post at /compare/conductor-alternatives. */
export function ConductorAlternatives() {
  return <Post slug="conductor-alternatives" />
}
