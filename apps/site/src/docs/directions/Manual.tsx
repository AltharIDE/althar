import type { MouseEvent } from 'react'

import { CURRENT } from '../../content/changelog'
import { cx } from '../../lib/cx'
import { Blocks, numbering, Shell } from './bits'
import { chapter, CHAPTERS, PARTS, partOf, TASKS } from './content'
import type { DirectionProps } from './Directions'
import s from './Manual.module.css'

/*
 * A · Manual. The docs as one book, read in order: parts, chapters and
 * numbered sections, with numbered tables and figures and a summary at the
 * end of each chapter. The front door is the whole syllabus; a chapter
 * reads like the thesis, with the book's contents in a column beside it,
 * the chapter open in it with its sections.
 */

const goTo = (go: DirectionProps['go'], view: DirectionProps['view']) => (e: MouseEvent) => {
  e.preventDefault()
  go(view)
}

export function Manual({ view, go }: DirectionProps) {
  return <Shell>{view === 'front' ? <Syllabus go={go} /> : <ChapterPage go={go} />}</Shell>
}

function Syllabus({ go }: Pick<DirectionProps, 'go'>) {
  return (
    <main id="main" className={s.front}>
      <header className={s.head}>
        <p className={s.over}>Documentation · {CURRENT.version}</p>
        <h1 className={s.title}>The Althar manual</h1>
        <p className={s.lede}>
          How Althar works, in order: what it works with, how work is planned and run, where you come in, and running more at once. Each
          chapter builds on the ones before it.
        </p>
      </header>
      <ol className={s.parts}>
        {PARTS.map((part) => (
          <li key={part.no} className={s.part}>
            <h2 className={s.partName}>
              <span>Part {part.no}</span>
              {part.name}
            </h2>
            <ol className={s.chapters}>
              {part.chapters.map((c) => (
                <li key={c.slug}>
                  <a href="#a-page" onClick={goTo(go, 'page')} className={s.chapterLink}>
                    <span className={s.no}>{c.no}</span>
                    <b>{c.name}</b>
                    <span className={s.note}>{c.note}</span>
                  </a>
                  {c.sections.length > 0 && (
                    <ol className={s.sections}>
                      {c.sections.map((name, i) => (
                        <li key={name}>
                          <span className={s.secNo}>
                            {c.no}.{i + 1}
                          </span>
                          {name}
                        </li>
                      ))}
                    </ol>
                  )}
                </li>
              ))}
            </ol>
          </li>
        ))}
      </ol>
    </main>
  )
}

function ChapterPage({ go }: Pick<DirectionProps, 'go'>) {
  const here = chapter(TASKS.slug)
  const part = partOf(TASKS.slug)
  const labels = numbering(TASKS.sections, here.no)
  const at = CHAPTERS.indexOf(here)
  const before = CHAPTERS[at - 1]!
  const after = CHAPTERS[at + 1]!
  const readFirst = chapter(TASKS.before)
  return (
    <main id="main" className={s.sheet}>
      <nav className={s.contents} aria-label="Contents">
        <a href="#a" onClick={goTo(go, 'front')} className={s.contentsHead}>
          Contents
        </a>
        <ol>
          {PARTS.map((p) => (
            <li key={p.no}>
              <p className={s.contentsPart}>
                {p.no} · {p.name}
              </p>
              <ol>
                {p.chapters.map((c) => (
                  <li key={c.slug}>
                    <a href="#a-page" aria-current={c.slug === here.slug ? 'page' : undefined} className={s.contentsChapter}>
                      <span>{c.no}</span>
                      {c.name}
                    </a>
                    {c.slug === here.slug && (
                      <ol className={s.contentsSections}>
                        {TASKS.sections.map((sec, i) => (
                          <li key={sec.id}>
                            <a href={`#a-page`} className={cx(i === 0 && s.on)}>
                              <span>
                                {here.no}.{i + 1}
                              </span>
                              {sec.title}
                            </a>
                          </li>
                        ))}
                      </ol>
                    )}
                  </li>
                ))}
              </ol>
            </li>
          ))}
        </ol>
      </nav>

      <article className={s.article}>
        <header className={s.chapterHead}>
          <p className={s.chapterNo}>
            Chapter {here.no} · Part {part.no}, {part.name}
          </p>
          <h1 className={s.chapterTitle}>{TASKS.title}</h1>
          <p className={s.chapterLede}>{TASKS.lede}</p>
          <p className={s.readFirst}>
            Read first:{' '}
            <a href="#a-page">
              {readFirst.no} {readFirst.name}
            </a>
          </p>
        </header>

        {TASKS.sections.map((sec, i) => (
          <section key={sec.id} className={s.section}>
            <h2>
              <span className={s.sectionNo}>
                {here.no}.{i + 1}
              </span>
              {sec.title}
            </h2>
            <Blocks blocks={sec.blocks} labels={labels} />
          </section>
        ))}

        <section className={s.summary}>
          <h2>In short</h2>
          <ul>
            {TASKS.summary.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
        </section>

        <nav className={s.turn} aria-label="Previous and next chapters">
          <a href="#a-page">
            <span>← Chapter {before.no}</span>
            <b>{before.name}</b>
          </a>
          <a href="#a-page" className={s.next}>
            <span>Chapter {after.no} →</span>
            <b>{after.name}</b>
          </a>
        </nav>
      </article>
    </main>
  )
}
