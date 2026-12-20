import { Button } from '@althar/ui/primitives'

import { SOURCES } from '../record.ts'
import { CHAPTERS } from '../story.ts'
import { inlineCode } from './Hunk.tsx'
import s from './Brief.module.css'

/*
 * What the change does and why, before any of its code: what the person
 * asked, what it changes in two lines, and the number that moved. Read
 * first in the chapters' guide.
 */

export function Brief({ onStart }: { onStart?: () => void }) {
  const first = CHAPTERS[0]
  return (
    <section className={s.brief}>
      <h2 className={s.title}>In brief</h2>
      <blockquote className={s.asked}>
        <span className={s.who}>What you asked</span>
        {SOURCES.brief!.quote}
      </blockquote>
      <p className={s.lede}>
        {inlineCode(
          'Each task with an open pull request polled its own checks once a minute, and GitHub refused the calls past its limit. Now one loop per connected host reads every open pull request’s checks in as few calls as the host allows, keeps them on the link, and wakes a lead once when its checks go red.',
        )}
      </p>
      <dl className={s.facts}>
        <div>
          <dt>Calls to GitHub, a minute</dt>
          <dd>
            <span className={s.was}>28</span> <span className={s.now}>1.3</span>
          </dd>
        </div>
        <div>
          <dt>A failure reaches the lead</dt>
          <dd>
            <span className={s.was}>up to 60 s</span> <span className={s.now}>up to 45 s</span>
          </dd>
        </div>
        <div>
          <dt>Woken for one failure</dt>
          <dd>
            <span className={s.was}>each minute it stays red</span> <span className={s.now}>once</span>
          </dd>
        </div>
      </dl>
      {onStart !== undefined && first !== undefined && (
        <div className={s.start}>
          <Button trailingIcon="arrow" kbd="J" onClick={onStart}>
            Start with {first.title.toLowerCase()}
          </Button>
        </div>
      )}
    </section>
  )
}
