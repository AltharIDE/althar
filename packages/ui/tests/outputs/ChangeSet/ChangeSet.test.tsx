import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { GEMINI_PRO, OPUS, SONNET } from '../../../src/fixtures/world/models'
import { GITHUB } from '../../../src/fixtures/work/outputs'
import { ChangeState, CheckState } from '../../../src/foundations/vocabulary'
import { ChangeSet, foldersOf, groupsOf, type PullRequest } from '../../../src/outputs/ChangeSet/ChangeSet'
import type { ChangedFile } from '../../../src/primitives/FileChanges/FileChanges'

/*
 * What a task changed, on the Outputs page: where it stands, its checks and
 * review in a line each, and its files, under their folders where that helps.
 */

const files = (...paths: string[]): ChangedFile[] => paths.map((path) => ({ path, add: 3, del: 1 }))
const one = (more: Partial<PullRequest> = {}): PullRequest[] => [
  { repo: 'stripe-internal/kestrel-api', number: 1191, files: files('src/refunds/create.ts'), ...more },
]

describe('where a change stands', () => {
  it('names its pull request without a link where it has no host', () => {
    render(<ChangeSet state={ChangeState.Ready} prs={one({ url: 'https://github.com/stripe-internal/kestrel-api/pull/1191' })} />)
    expect(screen.getByText('PR #1191')).toBeInTheDocument()
    expect(screen.queryByRole('link')).not.toBeInTheDocument()
  })

  it('names its branch, and counts the commits its remote does not have yet', () => {
    render(
      <ChangeSet
        state={ChangeState.Branch}
        branch="althar/add-a-retry"
        prs={one({ number: undefined })}
        remote={{ name: 'origin', pushed: true, ahead: 3 }}
      />,
    )
    expect(screen.getByText('althar/add-a-retry')).toBeInTheDocument()
    expect(screen.getByText('3 commits not pushed')).toBeInTheDocument()
  })

  it('says nothing of its remote once it has every commit, and says what no commit has', () => {
    render(
      <ChangeSet
        state={ChangeState.Branch}
        branch="althar/add-a-retry"
        prs={one({ number: undefined })}
        remote={{ name: 'origin', pushed: true, ahead: 0 }}
        uncommitted={1}
      />,
    )
    expect(screen.queryByText(/pushed|origin/)).not.toBeInTheDocument()
    expect(screen.getByText('Uncommitted changes in 1 file')).toBeInTheDocument()
  })

  it('says a pull request accepted into its merge queue is there, beside it', () => {
    render(<ChangeSet state={ChangeState.Queued} host={GITHUB} prs={one()} />)
    expect(screen.getByText('In the merge queue')).toBeInTheDocument()
  })

  it('says how big a change of one file is', () => {
    render(<ChangeSet state={ChangeState.Ready} host={GITHUB} prs={one()} />)
    expect(screen.getByText('1 file')).toBeInTheDocument()
  })
})

describe('its checks and review, a line each', () => {
  it('says one check passed', () => {
    render(<ChangeSet state={ChangeState.Ready} prs={one()} checks={[{ id: 'unit', name: 'Unit', state: CheckState.Passed }]} />)
    expect(screen.getByRole('button', { name: 'Its checks: 1 check passed' })).toBeInTheDocument()
  })

  it('names every check that failed', () => {
    render(
      <ChangeSet
        state={ChangeState.Ready}
        prs={one()}
        checks={[
          { id: 'unit', name: 'Unit', state: CheckState.Failed },
          { id: 'lint', name: 'Lint', state: CheckState.Passed },
          { id: 'e2e', name: 'Integration', state: CheckState.Failed },
        ]}
      />,
    )
    expect(screen.getByRole('button', { name: 'Its checks: 2 checks failed: Unit, Integration' })).toBeInTheDocument()
  })

  it('gives a review its own line without any checks, by who asked for changes', () => {
    render(<ChangeSet state={ChangeState.Ready} prs={one()} review={{ state: CheckState.Failed, by: [SONNET] }} />)
    expect(screen.queryByRole('button', { name: /Its checks/ })).not.toBeInTheDocument()
    expect(screen.getByText(/Changes asked by/)).toBeInTheDocument()
  })

  it('says a review still going is being done, and by whom', () => {
    render(<ChangeSet state={ChangeState.Ready} prs={one()} review={{ state: CheckState.Running, by: [OPUS] }} />)
    expect(screen.getByText(/Being reviewed by/)).toBeInTheDocument()
  })

  it('reads two reviewers as a list, and three as A, B and C', () => {
    const { unmount } = render(
      <ChangeSet state={ChangeState.Ready} prs={one()} review={{ state: CheckState.Passed, by: [SONNET, OPUS] }} />,
    )
    expect(screen.getByText(/^Reviewed by/)).toHaveTextContent('Reviewed by Claude Sonnet 5 and Claude Opus 5')
    unmount()
    render(<ChangeSet state={ChangeState.Ready} prs={one()} review={{ state: CheckState.Passed, by: [SONNET, OPUS, GEMINI_PRO] }} />)
    expect(screen.getByText(/^Reviewed by/)).toHaveTextContent('Reviewed by Claude Sonnet 5, Claude Opus 5 and Gemini 3 Pro')
  })

  it('names a reviewer once where the same model reviewed twice', () => {
    render(<ChangeSet state={ChangeState.Ready} prs={one()} review={{ state: CheckState.Passed, by: [SONNET, OPUS, SONNET] }} />)
    expect(screen.getByText(/^Reviewed by/)).toHaveTextContent('Reviewed by Claude Sonnet 5 and Claude Opus 5')
  })
})

describe('how its checks went, once they pass', () => {
  const unit = { id: 'unit', name: 'Unit', state: CheckState.Passed }

  it.each([
    [{ pushes: 1, fixes: 0 }, 'on the first push'],
    [{ pushes: 3, fixes: 0 }, 'on every push'],
    [{ pushes: 2, fixes: 1 }, 'after 1 fix'],
    [{ pushes: 4, fixes: 3 }, 'after 3 fixes'],
  ])('says %o as “%s”, after the line that says they passed', (went, said) => {
    render(<ChangeSet state={ChangeState.Ready} prs={one()} checks={[unit]} went={went} />)
    const line = screen.getByRole('button', { name: `Its checks: 1 check passed, ${said}` })
    expect(line).toHaveTextContent(`1 check passed${said}`)
  })

  it('says it once merged, as how the change went', () => {
    render(<ChangeSet state={ChangeState.Merged} prs={one()} checks={[unit]} went={{ pushes: 1, fixes: 0 }} />)
    expect(screen.getByRole('button', { name: 'Its checks: 1 check passed, on the first push' })).toBeInTheDocument()
  })

  it('says nothing beside a failure, checks still running, or one waiting on you', () => {
    const went = { pushes: 1, fixes: 0 }
    for (const state of [CheckState.Failed, CheckState.Running, CheckState.Held]) {
      render(<ChangeSet state={ChangeState.Ready} prs={one()} checks={[unit, { id: 'e2e', name: 'E2E', state }]} went={went} />)
      expect(screen.queryByText(/first push/)).not.toBeInTheDocument()
      cleanup()
    }
  })

  it('says nothing where Althar doesn’t know how they went', () => {
    render(<ChangeSet state={ChangeState.Ready} prs={one()} checks={[unit]} />)
    expect(screen.getByRole('button', { name: 'Its checks: 1 check passed' })).toBeInTheDocument()
  })

  it('says it on the line of what merging needs once its checks are met, never while they fail', () => {
    const met = { kind: 'checks', state: 'met', have: 1, need: 1 } as const
    const { rerender } = render(
      <ChangeSet state={ChangeState.Ready} host={GITHUB} prs={one()} checks={[unit]} needs={[met]} went={{ pushes: 2, fixes: 1 }} />,
    )
    expect(screen.getByRole('button', { name: /1 check passed/ })).toHaveTextContent('1 check passedafter 1 fix')
    rerender(
      <ChangeSet
        state={ChangeState.Ready}
        host={GITHUB}
        prs={one()}
        checks={[{ ...unit, state: CheckState.Failed }]}
        needs={[{ kind: 'checks', state: 'unmet', have: 0, need: 1, who: ['Unit'] }]}
        went={{ pushes: 2, fixes: 1 }}
      />,
    )
    expect(screen.queryByText('after 1 fix')).not.toBeInTheDocument()
    // None required: nothing passed to say how it went.
    rerender(
      <ChangeSet
        state={ChangeState.Ready}
        host={GITHUB}
        prs={one()}
        checks={[unit]}
        needs={[{ kind: 'checks', state: 'met', have: 0, need: 0, required: [] }]}
        went={{ pushes: 2, fixes: 1 }}
      />,
    )
    expect(screen.getByText('No checks required')).toBeInTheDocument()
    expect(screen.queryByText('after 1 fix')).not.toBeInTheDocument()
  })
})

describe('its files, under their folders where that helps', () => {
  it('lists a few files with no headings where most folders hold one, and under each folder where they hold several', () => {
    expect(groupsOf(files('README.md', 'apps/cli/package.json', 'apps/site/package.json', 'package.json'))).toBeNull()
    expect(
      groupsOf(files('src/b.ts', 'README.md', 'src/a.ts', 'test/a.test.ts', 'test/b.test.ts', 'src/c.ts'))?.map((folder) => [
        folder.path,
        folder.files.map((file) => file.path),
      ]),
    ).toEqual([
      ['', ['README.md']],
      ['src', ['src/a.ts', 'src/b.ts', 'src/c.ts']],
      ['test', ['test/a.test.ts', 'test/b.test.ts']],
    ])
  })

  it('heads the files at the top of the repository with its name', () => {
    render(
      <ChangeSet
        state={ChangeState.Ready}
        prs={one({ files: files('README.md', 'src/a.ts', 'src/b.ts', 'src/c.ts') })}
        onOpenFile={vi.fn()}
      />,
    )
    expect(screen.getByText('kestrel-api')).toBeInTheDocument()
    expect(screen.getByText('src')).toBeInTheDocument()
    expect(screen.queryByText('Top level')).not.toBeInTheDocument()
  })

  it('keeps a folder whole when only some of it is in subfolders and it holds no more than half the change', () => {
    const folders = foldersOf(
      files('apps/desktop/main.ts', 'apps/site/index.ts', 'apps/README.md', 'docs/retry.md', 'src/limit.ts', 'lib/x.ts'),
    )
    expect(folders.map((f) => [f.path, f.files.length])).toEqual([
      ['apps', 3],
      ['docs', 1],
      ['lib', 1],
      ['src', 1],
    ])
  })

  it('splits a folder holding most of the change into its own folders, keeping its own files under it', () => {
    const folders = foldersOf(files('packages/ui/a.ts', 'packages/ui/b.ts', 'packages/runtime/c.ts', 'packages/README.md', 'README.md'))
    expect(folders.map((f) => [f.path, f.files.length])).toEqual([
      ['packages/ui', 2],
      ['', 1],
      ['packages', 1],
      ['packages/runtime', 1],
    ])
  })

  it('opens a file at the top of the repository by its own path', () => {
    const onOpenFile = vi.fn()
    render(<ChangeSet state={ChangeState.Ready} prs={one({ files: files('src/limit.ts', 'README.md') })} onOpenFile={onOpenFile} />)
    // The top of the repository first, each file there to press.
    expect(screen.getAllByRole('button', { name: /^Open the diff of/ }).map((button) => button.getAttribute('aria-label'))).toEqual([
      'Open the diff of README.md',
      'Open the diff of src/limit.ts',
    ])
    fireEvent.click(screen.getByRole('button', { name: 'Open the diff of README.md' }))
    fireEvent.click(screen.getByRole('button', { name: 'Open the diff of src/limit.ts' }))
    expect(onOpenFile.mock.calls).toEqual([['README.md'], ['src/limit.ts']])
  })
})
