import { type FormEvent, useState } from 'react'

import { type Words, words } from '@althar/words'

import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Button } from '../../primitives/Button/Button'
import { Field } from '../../primitives/Field/Field'
import { Problem } from '../../primitives/Problem/Problem'
import s from './Skills.module.css'

/*
 * Adding a skill from GitHub: a repository looked in for its skill folders,
 * then the one chosen read before it is added. A card shows where it is
 * from, the commit it is pinned to, its licence, what Althar noticed in it,
 * every file and what changes from the version added before, and only
 * Install puts it in. Nothing in a skill is run by Althar; an agent may run
 * its scripts, under the task's rules.
 */

/* ---- installing from GitHub ------------------------------------------------------- */

export type SkillInstallText = Words['kit']['setup']['skillInstall']

export const skillInstallText: SkillInstallText = words.kit.setup.skillInstall

export type SkillInstallProps = RootProps<
  'div',
  {
    /** The skill folders found in the repository asked for, once it has been looked in. */
    found: { repo: string; sha: string; paths: readonly string[] } | null
    busy: boolean
    /** Why it couldn't be looked in or fetched, in the person's words. */
    error: string | null
    onFind: (source: string) => void
    onReview: (subpath: string) => void
    text?: Partial<SkillInstallText>
  }
>

/** A repository to look in for skills, then the folder to review. */
export function SkillInstall({ found, busy, error, onFind, onReview, text, className, ...rest }: SkillInstallProps) {
  const t = { ...skillInstallText, ...text }
  const [source, setSource] = useState('')
  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (source.trim() !== '') onFind(source.trim())
  }
  return (
    <div className={cx(s.install, className)} {...rest}>
      <form className={s.ask} onSubmit={submit}>
        <Field aria-label={t.label} placeholder={t.placeholder} value={source} onChange={(event) => setSource(event.target.value)} />
        <Button type="submit" disabled={busy || source.trim() === ''}>
          {busy ? t.finding : t.find}
        </Button>
      </form>
      {error !== null && <Problem>{error}</Problem>}
      {found !== null && (
        <div className={s.found}>
          <span className={s.label}>
            {t.choose} · {found.repo} @ <code>{found.sha.slice(0, 8)}</code>
          </span>
          {found.paths.length === 0 && <p className={s.quiet}>{t.none}</p>}
          <ul className={s.paths}>
            {found.paths.map((path) => (
              <li key={path}>
                <code>{path || '/'}</code>
                <Button size="small" variant="quiet" disabled={busy} onClick={() => onReview(path)}>
                  {t.review}
                </Button>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  )
}

/* ---- the review card --------------------------------------------------------------- */

export interface SkillReviewModel {
  id: string
  repo: string
  ref: string
  sha: string
  subpath: string
  license: string | null
  description: string | null
  instructions: string
  files: readonly { path: string; bytes: number; executable: boolean }[]
  findings: readonly { level: 'reject' | 'flag'; message: string; path?: string }[]
  installable: boolean
  /** Where the version installed under the same name is from, where it isn't this repository: installing replaces it. */
  replaces: string | null
  /** An update of the one installed, rather than a first install. */
  update: boolean
  changes: readonly {
    path: string
    change: 'added' | 'removed' | 'changed'
    lines: readonly { kind: 'same' | 'added' | 'removed'; text: string }[]
  }[]
}

export type SkillReviewText = Words['kit']['setup']['skillReview']

export const skillReviewText: SkillReviewText = words.kit.setup.skillReview

export type SkillReviewProps = RootProps<
  'section',
  {
    card: SkillReviewModel
    busy: boolean
    onInstall: (replace: boolean) => void
    onCancel: () => void
    text?: Partial<SkillReviewText>
  }
>

/** One version of a skill from GitHub, as it would be installed: read it, then install it or not. */
export function SkillReview({ card, busy, onInstall, onCancel, text, className, ...rest }: SkillReviewProps) {
  const t = { ...skillReviewText, ...text }
  const refused = card.findings.filter((finding) => finding.level === 'reject')
  const flagged = card.findings.filter((finding) => finding.level === 'flag')
  // Every file is shown before it is installed: a first install's SKILL.md as the instructions, the rest in full;
  // an update or a replacement as what changes from the version installed.
  const shown = card.update || card.replaces !== null ? card.changes : card.changes.filter((change) => change.path !== 'SKILL.md')
  return (
    <section className={cx(s.card, className)} aria-label={card.id} {...rest}>
      <header className={s.head}>
        <h3 className={s.title}>{card.id}</h3>
        {card.description !== null && <p className={s.description}>{card.description}</p>}
        <dl className={s.facts}>
          <dt>{t.from}</dt>
          <dd>
            {card.repo}/{card.subpath} @ <code>{card.sha.slice(0, 12)}</code> ({card.ref})
          </dd>
          <dt>{t.license}</dt>
          <dd>{card.license ?? t.noLicense}</dd>
        </dl>
      </header>
      {refused.length > 0 && <Findings title={t.refused} findings={refused} tone="refused" />}
      {flagged.length > 0 && <Findings title={t.noted} findings={flagged} tone="noted" />}
      <div className={s.part}>
        <span className={s.label}>{t.files}</span>
        <ul className={s.files}>
          {card.files.map((file) => (
            <li key={file.path}>
              <code>{file.path}</code>
              <span className={s.quiet}>
                {t.size(file.bytes)}
                {file.executable && ` · ${t.script}`}
              </span>
            </li>
          ))}
        </ul>
      </div>
      {!card.update && (
        <div className={s.part}>
          <span className={s.label}>{t.instructions}</span>
          <pre className={s.instructions}>{card.instructions}</pre>
        </div>
      )}
      {shown.length > 0 && (
        <div className={s.part}>
          <span className={s.label}>{card.update || card.replaces !== null ? t.changes : t.rest}</span>
          {shown.map((change) => (
            <div key={change.path} className={s.change}>
              <span className={s.changePath}>
                <code>{change.path}</code> <span className={s.quiet}>{t.change[change.change]}</span>
              </span>
              {change.lines.length > 0 ? (
                <pre className={s.diff}>
                  {change.lines.map((line, at) => (
                    <span key={at} className={cx(s.line, line.kind === 'added' && s.plus, line.kind === 'removed' && s.minus)}>
                      {line.kind === 'added' ? '+ ' : line.kind === 'removed' ? '− ' : '  '}
                      {line.text}
                      {'\n'}
                    </span>
                  ))}
                </pre>
              ) : (
                change.change !== 'removed' && <span className={s.quiet}>{t.unshown}</span>
              )}
            </div>
          ))}
        </div>
      )}
      <footer className={s.actions}>
        <Button variant="quiet" onClick={onCancel} disabled={busy}>
          {t.cancel}
        </Button>
        {/* One that can't be installed has no Install to press: why is said above, and Cancel leaves. */}
        {card.installable && (
          <Button variant="signal" disabled={busy} onClick={() => onInstall(card.replaces !== null)}>
            {card.replaces !== null ? t.replace(card.replaces) : card.update ? t.update : t.install}
          </Button>
        )}
      </footer>
    </section>
  )
}

function Findings({ title, findings, tone }: { title: string; findings: SkillReviewModel['findings']; tone: 'refused' | 'noted' }) {
  return (
    <div className={cx(s.part, s.findings, tone === 'refused' ? s.refused : s.noted)}>
      <span className={s.label}>{title}</span>
      <ul>
        {findings.map((finding, at) => (
          <li key={at}>
            {finding.message}
            {finding.path !== undefined && (
              <>
                {' '}
                <code>{finding.path}</code>
              </>
            )}
          </li>
        ))}
      </ul>
    </div>
  )
}
