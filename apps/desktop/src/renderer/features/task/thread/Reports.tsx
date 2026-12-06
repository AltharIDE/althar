import { Issue } from '@althar/ui/coordinator'
import { Verdict } from '@althar/ui/foundations'
import { AltharLine, Markdown, Reviewer } from '@althar/ui/thread'
import { createContext, useContext } from 'react'

import { productBrand, productName } from '../../../shared/words/products'
import type { StepResult } from '../../../shared/thread/thread'
import { text as threadText } from '../../../shared/thread/ThreadBlocks'

/*
 * What a review and Althar's own publishing reported, as a task's thread
 * draws them and its Graph face opens them: the reviewer's verdict and
 * findings, then its summary; Althar's words and the pull request under them.
 */

export const reportText = {
  /** A pull request the task opened, or a branch it pushed, where Althar's report doesn't say. */
  opened: (name: string) => `Opened ${name}.`,
  pushed: 'Pushed the branch.',
  /** A review after a merge, in the same task: which pull request it read. */
  afterMerge: (words: string) => `Reviewed what ${words} merged.`,
  /** Its findings, none blocking or major, stay in the thread: nothing comes back to the person. */
  kept: 'None major',
}

/**
 * Opens the task's Changes view on a review's finding, by the review's
 * report (its item in the thread) and where the finding is in its list:
 * where a task's change can be shown.
 */
export const OpenFinding = createContext<((review: string, index?: number) => void) | null>(null)

/**
 * A review's report: its verdict and each finding in a line, opening it in the code; then what the reviewer said. Under its
 * line in the thread (`said` off), which says its verdict already, the findings and words alone.
 */
export function ReviewReport({ id, result, said = true }: { id: string; result: StepResult; said?: boolean }) {
  const open = useContext(OpenFinding)
  return (
    <>
      {/* A review after a merge says which merge it read: the task's other changes carried on meanwhile. */}
      {result.afterMerge !== undefined && <AltharLine>{reportText.afterMerge(result.afterMerge.words)}</AltharLine>}
      <Reviewer
        said={said}
        verdict={result.verdict === 'pass' ? Verdict.Pass : Verdict.Changes}
        findings={result.findings.map((finding, index) => ({
          id: `${id}-${index}`,
          weight: finding.severity,
          ...(finding.file === null ? {} : { at: finding.line === null ? finding.file : `${finding.file}:${finding.line}` }),
          ...(finding.title === undefined ? {} : { title: finding.title }),
          claim: finding.claim,
        }))}
        {...(open === null ? {} : { onOpen: (index: number) => open(id, index) })}
      />
      {result.summary !== '' && <Markdown source={result.summary} />}
    </>
  )
}

/** Althar's own words for what it published, and the pull request under them. */
export function PublishedReport({ result }: { result: StepResult }) {
  const change = result.change
  const said = result.summary.trim()
  return (
    <>
      <AltharLine>
        {said !== '' ? said : change === null ? reportText.pushed : reportText.opened(`${change.short} ${change.prefix}${change.number}`)}
      </AltharLine>
      {change !== null && (
        <Issue
          mark={productBrand(change.product)}
          source={productName(change.product)}
          id={`${change.short} ${change.prefix}${change.number}`}
          title={change.title}
          href={change.url}
          meta={[change.repository, change.draft ? threadText.change.draft : threadText.change[change.state]].join(' · ')}
        />
      )}
    </>
  )
}
