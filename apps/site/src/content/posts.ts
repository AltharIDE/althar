import { Lexer, type Token, type Tokens } from 'marked'

import { slug } from '../thesis/prose'

/*
 * The site's posts: guides written for a search someone makes ("Conductor
 * alternatives", "run Claude Code and Codex together"), each a Markdown file
 * in posts/, a few lines of front matter over its body. A post's sections
 * are its ## headings; a section's ### headings are its entries (a tool in a
 * list of them, a question in its questions). The page (posts/Post.tsx) draws
 * the head, the contents, the download and the links to the rest.
 *
 * A prototype, beside the comparison pages (compare/): in development only.
 */

export interface Entry {
  id: string
  title: string
  body: Token[]
}

export interface Section {
  id: string
  title: string
  /** What comes before its first entry. */
  body: Token[]
  entries: Entry[]
}

export interface Post {
  slug: string
  title: string
  /** At most 160 characters: what search results show. */
  description: string
  /** The day its facts were last checked, YYYY-MM-DD. */
  updated: string
  /** What it is about, in a word or two, over its title. */
  topic: string
  intro: Token[]
  sections: Section[]
  /** About how long it takes to read, in minutes. */
  minutes: number
}

/** The front matter: `key: value` lines between two `---`. */
function frontMatter(source: string): { meta: Record<string, string>; body: string } {
  const m = /^---\n([\s\S]*?)\n---\n/.exec(source)
  if (!m) return { meta: {}, body: source }
  const meta: Record<string, string> = {}
  for (const line of (m[1] ?? '').split('\n')) {
    const at = line.indexOf(':')
    if (at > 0) meta[line.slice(0, at).trim()] = line.slice(at + 1).trim()
  }
  return { meta, body: source.slice(m[0].length) }
}

/** The words a reader reads in a body of Markdown: its lists and tables too, not the addresses its links go to. */
const words = (markdown: string) =>
  markdown
    .replace(/\]\([^)]*\)/g, ']')
    .split(/\s+/)
    .filter((word) => /\w/.test(word)).length

/** A post from its file: the front matter, the opening, and each section with its entries. */
export function compilePost(source: string): Post {
  const { meta, body } = frontMatter(source)
  const tokens = Lexer.lex(body).filter((t) => t.type !== 'space')
  const intro: Token[] = []
  const sections: Section[] = []
  for (const t of tokens) {
    const h = t.type === 'heading' ? (t as Tokens.Heading) : null
    const section = sections.at(-1)
    if (h?.depth === 1) continue
    if (h?.depth === 2) {
      sections.push({ id: slug(h.text), title: h.text, body: [], entries: [] })
      continue
    }
    if (h?.depth === 3 && section) {
      section.entries.push({ id: slug(h.text), title: h.text, body: [] })
      continue
    }
    if (!section) intro.push(t)
    else if (section.entries.length > 0) section.entries.at(-1)?.body.push(t)
    else section.body.push(t)
  }
  const title =
    meta['title'] ??
    (tokens.find((t) => t.type === 'heading' && (t as Tokens.Heading).depth === 1) as Tokens.Heading | undefined)?.text ??
    ''
  return {
    slug: meta['slug'] ?? '',
    title,
    description: meta['description'] ?? '',
    updated: meta['updated'] ?? '',
    topic: meta['topic'] ?? 'Guide',
    intro,
    sections,
    minutes: Math.max(1, Math.round(words(body) / 230)),
  }
}

const FILES = import.meta.glob<string>('./posts/*.md', { eager: true, query: '?raw', import: 'default' })

export const POSTS: readonly Post[] = Object.values(FILES).map(compilePost)

export const postBySlug = (s: string) => POSTS.find((p) => p.slug === s)

/** The comparison pages a post can send you to, by the tool's name as an entry is titled. */
export const COMPARISONS: Record<string, string> = { 'T3 Code': '/compare/t3-code' }
