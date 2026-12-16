import { words } from '@althar/words'

import { Brand } from '../../foundations/brands/brands'
import type { SealFacts } from '../../seal/seal'
import type { PlanPreviewSample } from './PlanPreview'
import type { PullRequestPreviewSample } from './PullRequestPreview'

/*
 * The one task the previews show, where there is no real one to show: its
 * plan, its review and the pull request it opens. A consumer passes its own
 * words where it has a project's facts (its branch, its repository's
 * default, its tracker's key), and these where it has none.
 */

const said = words.kit.setup.taskPreviewSample

/** The review its seals say. */
export const TASK_PREVIEW_SEAL: SealFacts = { model: 'GPT-6.1 Sol', sha: '4e1c07a', passes: 2, date: '2026-10-31' }

/** The plan, as proposed; who runs each step is the consumer's to add, from its own models. */
export const PLAN_PREVIEW_SAMPLE: PlanPreviewSample = {
  task: 'DEV-212',
  title: said.title,
  steps: [
    { id: 'build', label: said.build },
    { id: 'test', label: said.test },
    { id: 'review', label: said.review },
  ],
}

/** The pull request it opens, and the branch it pushes. */
export const PULL_REQUEST_PREVIEW_SAMPLE: PullRequestPreviewSample = {
  title: said.title,
  number: '#212',
  author: 'balazs',
  commits: 3,
  base: 'main',
  branch: 'althar/dev-212-retry-checkout',
  body: said.body,
  pushed: said.pushed,
  issue: { key: 'DEV-212', tracker: Brand.Linear },
  facts: TASK_PREVIEW_SEAL,
}
