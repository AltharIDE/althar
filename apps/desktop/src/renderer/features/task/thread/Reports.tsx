import type { ReviewInstructions } from '@althar/contracts'
import { inOrder } from '@althar/ui/lib'
import { Issue } from '@althar/ui/coordinator'
import { Verdict } from '@althar/ui/foundations'
import { AltharLine, Markdown, Reviewer } from '@althar/ui/thread'
import { words } from '@althar/words'
import { createContext, type ReactNode, useContext } from 'react'

import { productBrand, productName } from '../../../shared/words/products'
import type { StepResult } from '../../../shared/thread/thread'
import { text as threadText } from '../../../shared/thread/ThreadBlocks'

/*
 * What a review and Althar's own publishing reported, as a task's thread
 * draws them and its Graph face opens them: the reviewer's verdict and
 * findings, then its summary; Althar's words and the pull request under them.
 */

export const reportText = words.app.task.reports

/**
 * The repository's own instructions a review was given in its brief, from its default branch (docs/decisions/reviews.md,
 * "The repository's review instructions"): each file, by its repository where it read several, and the branch it came
 * from; and the one too long to give whole. So the person sees what its reviewer went by.
 */
export function ReviewedWith({ instructions }: { instructions: ReadonlyArray<ReviewInstructions> }) {
  const repositories = [...new Set(instructions.map((file) => file.repository))]
  const cut = instructions.find((file) => file.cut)
  const several = repositories.length > 1
  return (
    <AltharLine>
      {inOrder(
        reportText.reviewedWith<ReactNode>(
          repositories.map((repository) => {
            const files = instructions.filter((file) => file.repository === repository)
            return {
              whose: several ? repository : null,
              files: files.map((file) => <code key={`${repository}/${file.path}`}>{file.path}</code>),
              branch: <code key={`branch:${repository}`}>{files[0]?.branch}</code>,
            }
          }),
          cut === undefined ? null : { whose: several ? cut.repository : null, path: <code key="cut">{cut.path}</code> },
        ),
      )}
    </AltharLine>
  )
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
      {/* What the repository asks of its reviewers, as its brief gave it: why the reviewer looked where it did. */}
      {result.instructions !== undefined && result.instructions.length > 0 && <ReviewedWith instructions={result.instructions} />}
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
