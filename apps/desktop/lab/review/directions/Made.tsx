import { CheckState, Icon } from '@althar/ui/foundations'
import { Checks, Delta } from '@althar/ui/primitives'
import { Markdown } from '@althar/ui/thread'
import { type ReactNode, useEffect, useRef, useState } from 'react'

import { DiffLineKind } from '@althar/ui/foundations'
import { fileOf, hunkOf } from '../change.ts'
import type { DirectionProps } from '../LabReview.tsx'
import { Hunk, inlineCode } from '../parts/Hunk.tsx'
import { SOURCES } from '../record.ts'
import { startAt } from '../state.ts'
import { P } from '../story.ts'
import s from './Made.module.css'

/*
 * E · What it made. The review starts from what the change made, not its
 * files: what the person sees on the card, what the lead is told, what goes
 * over the wire, what the database keeps, what the tests now promise, the
 * decision written down, and the plan beside what was done. Each is drawn
 * as itself, before and after where it had a before, with the code behind
 * it a press away, in place. J and K go from one to the next.
 */

const CHECKS = ['lint', 'unit (runtime)', 'CodeQL']

/** What a test file's change promises: the names of the tests it adds, and of those it takes out. */
const promises = (path: string) => {
  const lines = fileOf(path)?.hunks.flatMap((hunk) => hunk.lines) ?? []
  const named = (kind: DiffLineKind) =>
    lines.flatMap((line) => {
      if (line.kind !== kind) return []
      const found = /it(?:\.effect)?\('([^']+)'/.exec(line.text)
      return found === null ? [] : [found[1]!]
    })
  return { added: named(DiffLineKind.Added), removed: named(DiffLineKind.Removed) }
}

/** The decision record's new section, as it reads. */
const ADR = (fileOf(P.adr)?.hunks ?? [])
  .flatMap((hunk) => hunk.lines)
  .flatMap((line) => (line.kind === DiffLineKind.Added ? [line.text] : []))
  .join('\n')
  .replace(/^## /m, '### ')

interface Artifact {
  readonly id: string
  readonly title: string
  /** Its name along the top. */
  readonly short: string
  readonly kind: string
  readonly code: ReadonlyArray<string>
  readonly draw: () => ReactNode
}

const ARTIFACTS: ReadonlyArray<Artifact> = [
  {
    id: 'card',
    title: 'On the Outputs card',
    short: 'The card',
    kind: 'What you see',
    code: [`${P.checksWait}#0`, `${P.checksWait}#1`, `${P.checksWait}#2`, `${P.kitWords}#0`, `${P.outputs}#0`],
    draw: () => (
      <div className={s.sides}>
        <figure className={s.side}>
          <figcaption>Before</figcaption>
          <div className={s.sheet}>
            <Checks checks={CHECKS.map((name) => ({ id: name, name, state: CheckState.Passed }))} />
          </div>
        </figure>
        <figure className={s.side}>
          <figcaption>After</figcaption>
          <div className={s.sheet}>
            <Checks checks={CHECKS.map((name) => ({ id: name, name, state: CheckState.Passed }))} />
            <time className={s.seen} title="Sunday 20 December 2026, 15:21">
              Checked 1 min ago
            </time>
          </div>
        </figure>
      </div>
    ),
  },
  {
    id: 'lead',
    title: 'What the lead is told',
    short: 'The lead',
    kind: 'What agents read',
    code: [`${P.words}#0`, `${P.appear}#0`, `${P.followUps}#0`],
    draw: () => (
      <div className={s.sides}>
        <figure className={s.side}>
          <figcaption>Before, each minute it stays red</figcaption>
          <p className={s.message}>Checks failed on your pull request: lint. Read their logs and fix what the change broke.</p>
        </figure>
        <figure className={s.side}>
          <figcaption>After, once for each failure</figcaption>
          <p className={s.message}>
            The check lint failed on your pull request. Read its log with <code>read_checks</code> and fix what the change broke.
          </p>
        </figure>
      </div>
    ),
  },
  {
    id: 'wire',
    title: 'On the wire',
    short: 'The wire',
    kind: 'What clients read',
    code: [`${P.contract}#0`, `${P.apiSchema}#0`],
    draw: () => (
      <div className={s.sheet}>
        <p className={s.sheetName}>
          <code>ChangeChecks</code>, in every pull request a client reads
        </p>
        <table className={s.table}>
          <tbody>
            {[
              ['outcome', 'passed | failed | running', ''],
              ['passed · failed · running · total', 'number', ''],
              ['failing', 'string[]', ''],
              ['list', 'CheckRun[]', ''],
            ].map(([name, type]) => (
              <tr key={name}>
                <td className={s.field}>{name}</td>
                <td className={s.type}>{type}</td>
                <td />
              </tr>
            ))}
            <tr data-added>
              <td className={s.field}>seenAt</td>
              <td className={s.type}>string, optional</td>
              <td className={s.why}>Absent from a workspace before 0.12, so an older one still reads</td>
            </tr>
          </tbody>
        </table>
      </div>
    ),
  },
  {
    id: 'database',
    title: 'In the database',
    short: 'The database',
    kind: 'What is kept',
    code: [`${P.migration}#0`, `${P.schema}#0`, `${P.snapshots}#0`],
    draw: () => (
      <div className={s.sheet}>
        <p className={s.sheetName}>
          <code>external_links</code>, migration 0187
        </p>
        <table className={s.table}>
          <tbody>
            {['id', 'task_id', 'connection_id', 'url', 'snapshot', 'state', 'revision', 'created_at', 'updated_at'].map((name) => (
              <tr key={name}>
                <td className={s.field}>{name}</td>
                <td />
              </tr>
            ))}
            <tr data-added>
              <td className={s.field}>checks_seen_at</td>
              <td className={s.why}>When the watcher last read its checks; null until the first round</td>
            </tr>
            <tr data-added>
              <td className={s.field}>index on (connection_id, created_at) where open</td>
              <td className={s.why}>A round reads the 28 open links, not all 4,100</td>
            </tr>
          </tbody>
        </table>
      </div>
    ),
  },
  {
    id: 'tests',
    title: 'What the tests promise',
    short: 'The tests',
    kind: 'Behaviour',
    code: [`${P.watcherTest}#0`, `${P.ghTest}#0`, `${P.listeningTest}#0`],
    draw: () => {
      const groups = [
        { name: 'The checks watcher', ...promises(P.watcherTest) },
        { name: 'GitHub checks, many at once', ...promises(P.ghTest) },
        { name: 'Listening to a change', ...promises(P.listeningTest) },
      ]
      return (
        <div className={s.sheet}>
          {groups.map((group) => (
            <div key={group.name} className={s.spec}>
              <p className={s.sheetName}>{group.name}</p>
              <ul>
                {group.added.map((one) => (
                  <li key={one} data-added>
                    <span className={s.sign}>+</span>
                    {one}
                  </li>
                ))}
                {group.removed.map((one) => (
                  <li key={one} data-removed>
                    <span className={s.sign}>−</span>
                    {one}
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      )
    },
  },
  {
    id: 'record',
    title: 'The decision, written down',
    short: 'The decision',
    kind: 'docs/decisions/connections.md',
    code: [`${P.adr}#0`],
    draw: () => (
      <div className={s.sheet}>
        <Markdown source={ADR} size="panel" />
      </div>
    ),
  },
  {
    id: 'plan',
    title: 'The plan, and what was done',
    short: 'The plan',
    kind: 'Plan',
    code: [],
    draw: () => (
      <div className={s.sheet}>
        <ol className={s.plan}>
          {[
            { step: 'plan1', files: [P.model, P.ghChecks, P.gitlab, P.bitbucket, P.fake] },
            { step: 'plan2', files: [P.watcher, P.snapshots, P.followUps, P.migration] },
            { step: 'plan3', files: [P.listening, P.appear] },
            { step: 'plan4', files: [P.contract, P.checksWait, P.outputs] },
          ].map((one) => (
            <li key={one.step}>
              <Icon name="check" size={13} className={s.done} />
              <div>
                <p className={s.planStep}>{inlineCode(SOURCES[one.step]!.quote)}</p>
                <p className={s.planFiles}>{one.files.map((path) => path.slice(path.lastIndexOf('/') + 1)).join(' · ')}</p>
              </div>
            </li>
          ))}
          <li data-beyond>
            <Icon name="plus" size={13} className={s.done} />
            <div>
              <p className={s.planStep}>
                Beyond the plan, from the review: the follow-up keyed by what failed, and the index of open links.
              </p>
              <p className={s.planFiles}>commits 9c41e0a · 3b07d12</p>
            </div>
          </li>
        </ol>
      </div>
    ),
  },
]

export function Made({ keys }: DirectionProps) {
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set(startAt('') === '' ? [] : [startAt('')]))
  const [on, setOn] = useState(ARTIFACTS[0]!.id)
  const toggle = (id: string) =>
    setOpen((now) => {
      const next = new Set(now)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  const page = useRef<HTMLDivElement>(null)
  // The one in view is the one named along the top.
  useEffect(() => {
    const root = page.current
    if (root === null) return
    const seen = new IntersectionObserver(
      (entries) => {
        const top = entries.filter((entry) => entry.isIntersecting).sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top)[0]
        if (top !== undefined) setOn(top.target.id.replace(/^made-/, ''))
      },
      { root, rootMargin: '-60px 0px -55% 0px' },
    )
    for (const one of ARTIFACTS) {
      const element = document.getElementById(`made-${one.id}`)
      if (element !== null) seen.observe(element)
    }
    return () => seen.disconnect()
  }, [])
  keys.current = (event) => {
    const at = ARTIFACTS.findIndex((one) => one.id === on)
    const by = event.key === 'j' ? 1 : event.key === 'k' ? -1 : 0
    if (by === 0) return false
    const next = ARTIFACTS[at + by]
    if (next !== undefined) {
      setOn(next.id)
      document.getElementById(`made-${next.id}`)?.scrollIntoView({ behavior: 'smooth', block: 'start' })
    }
    return true
  }
  return (
    <div className={s.page} ref={page}>
      <div className={s.column}>
        <nav className={s.index} aria-label="What it made">
          {ARTIFACTS.map((one) => (
            <a
              key={one.id}
              href={`#made-${one.id}`}
              aria-current={on === one.id || undefined}
              onClick={(event) => {
                event.preventDefault()
                setOn(one.id)
                document.getElementById(`made-${one.id}`)?.scrollIntoView({ behavior: 'smooth', block: 'start' })
              }}
            >
              {one.short}
            </a>
          ))}
        </nav>
        {ARTIFACTS.map((one) => {
          const hunks = one.code.map(hunkOf)
          const add = hunks.reduce((sum, hunk) => sum + hunk.add, 0)
          const del = hunks.reduce((sum, hunk) => sum + hunk.del, 0)
          const files = new Set(hunks.map((hunk) => hunk.path)).size
          return (
            <section key={one.id} id={`made-${one.id}`} className={s.artifact} aria-label={one.title}>
              <header className={s.artifactHead}>
                <span className={s.kind}>{one.kind}</span>
                <h2 className={s.title}>{one.title}</h2>
              </header>
              {one.draw()}
              {one.code.length > 0 && (
                <>
                  <button type="button" className={s.behind} aria-expanded={open.has(one.id)} onClick={() => toggle(one.id)}>
                    <Icon name={open.has(one.id) ? 'chevronD' : 'chevron'} size={13} />
                    The code behind it
                    <span className={s.behindMeta}>
                      {files === 1 ? '1 file' : `${files} files`}
                      <Delta {...(add > 0 ? { add } : {})} {...(del > 0 ? { del } : {})} />
                    </span>
                  </button>
                  {open.has(one.id) && (
                    <div className={s.hunks}>
                      {one.code.map((id, index) => {
                        const before = one.code[index - 1]
                        const same = before !== undefined && before.split('#')[0] === id.split('#')[0]
                        return <Hunk key={id} excerpt={{ hunk: id }} showPath={!same} folded={id.includes('schema')} />
                      })}
                    </div>
                  )}
                </>
              )}
            </section>
          )
        })}
      </div>
    </div>
  )
}
