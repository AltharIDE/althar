import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { ReviewInstructions, ThreadItem } from '@althar/contracts'

import { ReviewCard } from '../../../../../src/renderer/features/task/thread/ReviewCard'
import { ReviewReport } from '../../../../../src/renderer/features/task/thread/Reports'
import { items } from '../../../../fixtures'

/*
 * The repository's own review instructions a reviewer was given (DEV-319), named in Althar's line above its report and
 * above a review draft's card, so the person sees what it went by: each file and the branch it was read from, and the
 * one too long to give whole.
 */

const REVIEW_MD: ReviewInstructions = { repository: 'api', path: 'REVIEW.md', branch: 'main', cut: false }

/** Althar's line saying this, its words after its name. */
const lineOf = (text: string) =>
  screen.getByText((_, element) => element?.tagName === 'SPAN' && element.parentElement?.tagName === 'P' && element.textContent === text)

const report = (instructions?: ReadonlyArray<ReviewInstructions>) => {
  const item = items.step({
    step: 'review',
    verdict: 'pass',
    summary: 'It holds.',
    ...(instructions === undefined ? {} : { instructions }),
  })
  if (item.kind !== 'step_result') throw new Error('Expected a report')
  return render(<ReviewReport id={item.id} result={item.content} />)
}

const card = (content: Partial<Extract<ThreadItem, { kind: 'review_draft' }>['content']>) => {
  const item = items.review(content)
  if (item.kind !== 'review_draft') throw new Error('Expected a review draft')
  const actions = { onChange: vi.fn(async () => {}), onPost: vi.fn(), onDiscard: vi.fn() }
  return render(<ReviewCard draft={item.content} actions={actions} />)
}

describe('what a reviewer went by', () => {
  it('names the file its report was given, and where it came from', () => {
    report([REVIEW_MD])
    expect(lineOf('Reviewed with REVIEW.md from main.')).toBeTruthy()
  })

  it('names each file, whose it is where there are several repositories, and the one given only in part', () => {
    report([REVIEW_MD, { ...REVIEW_MD, path: '.althar/review.md' }, { repository: 'web', path: 'REVIEW.md', branch: 'trunk', cut: true }])
    expect(
      lineOf(
        'Reviewed with api’s REVIEW.md and .althar/review.md from main, and web’s REVIEW.md from trunk. Only the start of web’s REVIEW.md was given: it’s too long.',
      ),
    ).toBeTruthy()
  })

  it('says nothing where the repository has none', () => {
    report()
    expect(screen.queryByText(/Reviewed with/)).toBeNull()
    report([])
    expect(screen.queryByText(/Reviewed with/)).toBeNull()
  })

  it('names them above a draft until it is posted or discarded', () => {
    const { unmount } = card({ instructions: [REVIEW_MD] })
    expect(lineOf('Reviewed with REVIEW.md from main.')).toBeTruthy()
    unmount()
    const posted = card({
      instructions: [REVIEW_MD],
      state: 'posted',
      verdict: 'approve',
      review: { url: 'https://github.com/kestrel/api/pull/1212#pullrequestreview-9', at: '2026-09-29T11:00:00.000Z' },
    })
    expect(screen.queryByText(/Reviewed with/)).toBeNull()
    posted.unmount()
    card({ instructions: [REVIEW_MD], state: 'discarded' })
    expect(screen.queryByText(/Reviewed with/)).toBeNull()
  })
})
