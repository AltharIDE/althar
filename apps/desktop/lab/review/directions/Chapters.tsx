import { Icon } from '@althar/ui/foundations'
import { Button, Delta } from '@althar/ui/primitives'
import { useEffect, useRef, useState } from 'react'

import { hunkOf } from '../change.ts'
import type { DirectionProps } from '../LabReview.tsx'
import { Hunk, inlineCode } from '../parts/Hunk.tsx'
import { Brief } from '../parts/Brief.tsx'
import { CHAPTERS } from '../story.ts'
import { startAt } from '../state.ts'
import s from './Chapters.module.css'

/*
 * A · Chapters. The change told as a guide, in the order the work was
 * reasoned through: what it does and why, then the core, then what it asks
 * of others, where it keeps things, what it took out, what the person sees,
 * and the tests; what tools made folded at the end. Each chapter is a page
 * of its hunks, not its files, each hunk with what it does in a line. The
 * outline says where you are and what you've read; J and K go on and back.
 */

const IN_BRIEF = 'brief'

export function Chapters({ keys }: DirectionProps) {
  const pages = [IN_BRIEF, ...CHAPTERS.map((one) => one.id)]
  const [on, setOn] = useState(startAt(IN_BRIEF))
  const [read, setRead] = useState<ReadonlySet<string>>(new Set())
  const page = useRef<HTMLDivElement>(null)
  const at = pages.indexOf(on)
  const go = (to: string) => {
    // Going on from a page reads it.
    if (pages.indexOf(to) > at) setRead((now) => new Set(now).add(on))
    setOn(to)
  }
  const step = (by: number) => {
    const next = pages[at + by]
    if (next !== undefined) go(next)
  }
  keys.current = (event) => {
    if (event.key === 'j' || event.key === ']') step(1)
    else if (event.key === 'k' || event.key === '[') step(-1)
    else return false
    return true
  }
  useEffect(() => {
    if (page.current !== null) page.current.scrollTop = 0
  }, [on])
  const chapter = CHAPTERS.find((one) => one.id === on)
  const next = CHAPTERS[at]
  const written = CHAPTERS.filter((one) => one.generated !== true)
  const readCount = written.filter((one) => read.has(one.id)).length

  return (
    <div className={s.guide}>
      <nav className={s.outline} aria-label="Chapters">
        <button type="button" className={s.item} aria-current={on === IN_BRIEF || undefined} onClick={() => go(IN_BRIEF)}>
          <span className={s.n}>
            <Icon name="info" size={13} />
          </span>
          <span className={s.name}>In brief</span>
        </button>
        <p className={s.progress}>
          {readCount} of {written.length} read
        </p>
        <ol className={s.list}>
          {CHAPTERS.map((one, index) => {
            const hunks = one.hunks.map(hunkOf)
            const add = hunks.reduce((sum, hunk) => sum + hunk.add, 0)
            const del = hunks.reduce((sum, hunk) => sum + hunk.del, 0)
            const files = new Set(hunks.map((hunk) => hunk.path)).size
            return (
              <li key={one.id}>
                {one.generated === true && <span className={s.rule} />}
                <button
                  type="button"
                  className={s.item}
                  aria-current={on === one.id || undefined}
                  data-read={read.has(one.id) || undefined}
                  data-made={one.generated || undefined}
                  onClick={() => go(one.id)}
                >
                  <span className={s.n}>
                    {read.has(one.id) ? <Icon name="check" size={13} /> : one.generated === true ? '' : index + 1}
                  </span>
                  <span className={s.name}>{one.title}</span>
                  <span className={s.meta}>
                    {files === 1 ? '1 file' : `${files} files`}
                    <Delta {...(add > 0 ? { add } : {})} {...(del > 0 ? { del } : {})} />
                  </span>
                </button>
              </li>
            )
          })}
        </ol>
      </nav>
      <div className={s.page} ref={page}>
        <article className={s.column}>
          {chapter === undefined ? (
            <Brief onStart={() => go(CHAPTERS[0]!.id)} />
          ) : (
            <>
              <header className={s.chapterHead}>
                <span className={s.kicker}>{chapter.generated === true ? 'Last' : `Chapter ${at} of ${written.length}`}</span>
                <h2 className={s.title}>{chapter.title}</h2>
                <p className={s.why}>{inlineCode(chapter.why)}</p>
              </header>
              <div className={s.hunks}>
                {chapter.hunks.map((id, index) => {
                  const previous = chapter.hunks[index - 1]
                  // A hunk of the file the one before showed says its file once.
                  const same = previous !== undefined && hunkOf(previous).path === hunkOf(id).path
                  return <Hunk key={id} excerpt={{ hunk: id }} showPath={!same} folded={chapter.generated === true} />
                })}
              </div>
            </>
          )}
          {chapter !== undefined && (
            <footer className={s.next}>
              {next !== undefined ? (
                <Button onClick={() => step(1)} trailingIcon="arrow" kbd="J">
                  {next.title}
                </Button>
              ) : (
                <span className={s.done}>
                  <Icon name="check" size={14} /> That’s the whole change
                </span>
              )}
            </footer>
          )}
        </article>
      </div>
    </div>
  )
}
