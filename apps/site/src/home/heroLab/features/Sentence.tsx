import { Fragment, type ReactNode, useRef, useState } from 'react'

import { Agent } from '../../../content/agents'
import { AgentMark } from '../../../shared/AgentMark'
import { Crop } from './Crop'
import { Head } from './Head'
import { type Region, shot, type ShotId } from './screens'
import x from './Sentence.module.css'

/*
 * PROTOTYPE (heroLab), features, B, "In a sentence": what Althar does, said
 * once, in large type, as you'd tell it to a friend. Its phrases are the
 * features; point at one, or focus it, and the part of the app it means
 * shows in the margin, level with it, as a book's sidenote does, cut from a
 * real screen. It stays until another is pointed at. On a phone, or anywhere
 * without a pointer, the part shows under the paragraph instead, for the
 * phrase last pressed.
 */

interface Phrase {
  id: string
  words: ReactNode
  shot: ShotId
  region: Region
}

const mark = (agent: Agent) => (
  <span className={x.mark} aria-hidden="true">
    <AgentMark agent={agent} size={28} />
  </span>
)

/** The paragraph: words between the phrases, and the phrases. */
const SAID: readonly (string | Phrase)[] = [
  'You ',
  { id: 'ask', words: 'ask the coordinator', shot: 'project-home', region: { x: 0, y: 6, w: 38, h: 46 } },
  ' in plain words, and ',
  { id: 'plan', words: 'it plans the work', shot: 'project-home', region: { x: 0.5, y: 53, w: 37, h: 34 } },
  '. ',
  {
    id: 'build',
    words: <>{mark(Agent.Claude)}Claude Code builds it</>,
    shot: 'graph',
    region: { x: 0, y: 14, w: 50, h: 56 },
  },
  ' in a worktree of its own, while ',
  {
    id: 'review',
    words: <>{mark(Agent.Codex)}Codex reviews it</>,
    shot: 'graph',
    region: { x: 30, y: 14, w: 54, h: 56 },
  },
  ', from another lab, ',
  { id: 'finding', words: 'each finding under its line', shot: 'review-code', region: { x: 21, y: 26, w: 61, h: 24 } },
  '. The lead ',
  { id: 'browser', words: 'tries what it built in a browser beside you', shot: 'browser', region: { x: 52, y: 2, w: 48, h: 50 } },
  ', ',
  { id: 'canvas', words: 'draws what isn’t built yet', shot: 'canvas', region: { x: 0, y: 0, w: 100, h: 100 } },
  ', and ',
  { id: 'chores', words: 'keeps the chores on a schedule', shot: 'automations', region: { x: 17, y: 16, w: 66, h: 54 } },
  '. You hear only of ',
  { id: 'needs', words: 'what needs you', shot: 'home', region: { x: 10, y: 6, w: 56, h: 46 } },
  '.',
]

const PHRASES = SAID.filter((p): p is Phrase => typeof p !== 'string')

export function Sentence() {
  const [on, setOn] = useState<string>(PHRASES[0]!.id)
  /** How far down the margin the part stands: level with its phrase's line. */
  const [top, setTop] = useState(0)
  const box = useRef<HTMLDivElement>(null)

  const margin = useRef<HTMLDivElement>(null)

  const show = (id: string, el: HTMLElement) => {
    setOn(id)
    const at = box.current?.getBoundingClientRect()
    const line = el.getClientRects()[0] ?? el.getBoundingClientRect()
    const phrase = PHRASES.find((p) => p.id === id)
    if (!at || !phrase) return
    // Level with its line, but never past the paragraph's foot: the part is as tall as the margin's width makes it.
    const s = shot(phrase.shot)
    const tall = (margin.current?.offsetWidth ?? 0) * ((phrase.region.h * s.height) / (phrase.region.w * s.width))
    setTop(Math.max(0, Math.min(line.top - at.top, at.height - tall)))
  }
  const shown = PHRASES.find((p) => p.id === on)!

  return (
    <section className={x.section} aria-labelledby="sentence-h">
      <Head id="sentence-h" start over="In a sentence" title="What it does," beat="all of it." />
      <div ref={box} className={x.box}>
        <p className={x.said}>
          {SAID.map((p, i) =>
            typeof p === 'string' ? (
              <Fragment key={i}>{p}</Fragment>
            ) : (
              // A span, not a button: a button never breaks across lines, and these are words in a paragraph.
              <span
                key={p.id}
                role="button"
                tabIndex={0}
                className={x.phrase}
                aria-pressed={p.id === on}
                onPointerEnter={(e) => e.pointerType === 'mouse' && show(p.id, e.currentTarget)}
                onFocus={(e) => show(p.id, e.currentTarget)}
                onClick={(e) => show(p.id, e.currentTarget)}
                onKeyDown={(e) => {
                  if (e.key !== 'Enter' && e.key !== ' ') return
                  e.preventDefault()
                  show(p.id, e.currentTarget)
                }}
              >
                {p.words}
              </span>
            ),
          )}
        </p>
        <div ref={margin} className={x.margin} aria-hidden="true">
          <div className={x.note} style={{ top }}>
            <Crop key={shown.id} id={shown.shot} region={shown.region} />
          </div>
        </div>
      </div>
      {/* Without a margin to stand in, the part pressed shows under the paragraph. */}
      <div className={x.slot} aria-hidden="true">
        <Crop key={shown.id} id={shown.shot} region={shown.region} />
      </div>
    </section>
  )
}
