import { field, NOT_THERE, said, type Service, serving, shaOf, textOf } from './service'

/** A pull request as Data Center holds one, with whether it merges by itself once it can. */
interface Pull {
  readonly id: number
  readonly source: string
  title: string
  readonly description: string
  draft: boolean
  merged: boolean
  autoMerge: boolean
}

const YOU = { id: 5, name: 'you', displayName: 'You', type: 'NORMAL', slug: 'you' }
const AT = 1_790_845_200_000
const SERVER = 'https://bitbucket.example.test'
const WEB = `${SERVER}/projects/MER/repos/api`
const REPOSITORY = { id: 7, slug: 'api', name: 'api', project: { key: 'MER' }, links: { self: [{ href: `${WEB}/browse` }] } }

/**
 * Bitbucket Data Center, at a version with auto-merge, with one repository,
 * MER/api: its pull requests, its tags, and the builds another service
 * reported on its commits.
 */
export const bitbucketDataCenterService = (): Service => {
  const pulls: Array<Pull> = []
  const comments: Array<string> = []
  const tags = new Map<string, string>()
  const builds: Array<{ readonly key: string; readonly sha: string | undefined; readonly state: string }> = []
  let head = shaOf('main')

  const open = (source: string, title: string, description: string, draft: boolean) => {
    const pull: Pull = { id: pulls.length + 1, source, title, description, draft, merged: false, autoMerge: false }
    pulls.push(pull)
    return pull
  }
  const ref = (name: string, latestCommit: string) => ({
    id: `refs/heads/${name}`,
    displayId: name,
    latestCommit,
    repository: { slug: 'api', project: { key: 'MER' } },
  })
  const pullAnswer = (pull: Pull) => ({
    id: pull.id,
    version: 1,
    title: pull.title,
    description: pull.description,
    state: pull.merged ? 'MERGED' : 'OPEN',
    draft: pull.draft,
    fromRef: ref(pull.source, shaOf(pull.source)),
    toRef: ref('main', head),
    author: { user: YOU },
    reviewers: [],
    links: { self: [{ href: `${WEB}/pull-requests/${pull.id}` }] },
    updatedDate: AT,
  })
  const pullAt = (id: unknown) => pulls.find((pull) => pull.id === Number(id))
  const read = (id: unknown) => {
    const pull = pullAt(id)
    return said(pull && pullAnswer(pull))
  }
  const commentAnswer = (text: string, at: number) => ({ id: at + 1, text, author: YOU, updatedDate: AT, comments: [] })
  const page = (values: ReadonlyArray<unknown>) => said({ values, isLastPage: true })
  /** A build another service reported, the newest first. */
  const report = (tag: string, state: string) => void builds.unshift({ key: `release-${builds.length + 1}`, sha: tags.get(tag), state })

  const repo = '/projects/MER/repos/api'
  const pull = `${repo}/pull-requests/*`
  const git = `${SERVER}/rest/git/latest${repo}`
  return serving(
    { apiUrl: `${SERVER}/rest/api/latest`, webUrl: SERVER },
    [
      [
        'GET',
        '/application-properties',
        () => ({ headers: { 'x-ausername': 'you', 'x-auserid': '5' }, json: { version: '9.4.2', displayName: 'Bitbucket' } }),
      ],
      ['GET', '/users', () => page([YOU])],
      ['GET', '/projects', () => page([{ key: 'MER', name: 'Meridian' }])],
      ['GET', '/repos', () => page([REPOSITORY])],
      ['GET', repo, () => said(REPOSITORY)],
      ['GET', `${repo}/default-branch`, () => said({ displayId: 'main' })],
      [
        'GET',
        `${repo}/settings/pull-requests`,
        () => said({ mergeConfig: { defaultStrategy: { id: 'no-ff', enabled: true }, strategies: [{ id: 'no-ff' }, { id: 'squash' }] } }),
      ],
      ['GET', `${repo}/branches`, () => page([{ displayId: 'main', latestCommit: head }])],
      [
        'GET',
        `${repo}/pull-requests`,
        (_, sent) => {
          const at = new URL(sent.url).searchParams.get('at')
          return page(pulls.filter(({ source }) => at === `refs/heads/${source}`).map(pullAnswer))
        },
      ],
      [
        'POST',
        `${repo}/pull-requests`,
        (_, sent) => {
          const source = (field(sent, 'fromRef') as { readonly id: string }).id.replace('refs/heads/', '')
          return said(pullAnswer(open(source, textOf(sent, 'title'), textOf(sent, 'description'), field(sent, 'draft') === true)), 201)
        },
      ],
      ['GET', pull, ([id]) => read(id)],
      [
        'PUT',
        pull,
        ([id], sent) => {
          const pull = pullAt(id)
          if (pull !== undefined) Object.assign(pull, { title: textOf(sent, 'title'), draft: field(sent, 'draft') === true })
          return read(id)
        },
      ],
      [
        'POST',
        `${pull}/merge`,
        ([id]) => {
          const pull = pullAt(id)
          if (pull !== undefined) {
            pull.merged = true
            head = shaOf(`merged ${pull.id}`)
          }
          return read(id)
        },
      ],
      ['GET', `${pull}/auto-merge`, ([id]) => said(pullAt(id)?.autoMerge === true ? { autoMergeEnabled: true } : undefined)],
      [
        'POST',
        `${pull}/auto-merge`,
        ([id]) => {
          const pull = pullAt(id)
          if (pull !== undefined) pull.autoMerge = true
          return said({ autoMergeEnabled: true })
        },
      ],
      [
        'DELETE',
        `${pull}/auto-merge`,
        ([id]) => {
          const pull = pullAt(id)
          if (pull !== undefined) pull.autoMerge = false
          return { status: 204 }
        },
      ],
      [
        'GET',
        `${pull}/activities`,
        () =>
          page(
            comments.map((text, at) => ({
              id: 100 + at,
              action: 'COMMENTED',
              commentAction: 'ADDED',
              createdDate: AT,
              user: YOU,
              comment: commentAnswer(text, at),
            })),
          ),
      ],
      [
        'POST',
        `${pull}/comments`,
        (_, sent) => {
          comments.push(textOf(sent, 'text'))
          return said(commentAnswer(comments.at(-1) ?? '', comments.length - 1), 201)
        },
      ],
      // What `until` has that `since` hasn't: every change here has the branch's head.
      ['GET', `${repo}/commits`, () => page([])],
      [
        'GET',
        `${repo}/commits/*`,
        ([name = '']) => {
          const id = name === 'main' ? head : tags.get(name)
          return said(id === undefined ? undefined : { id })
        },
      ],
      [
        'GET',
        `${SERVER}/rest/build-status/latest/commits/*`,
        ([sha]) =>
          page(
            builds
              .filter((build) => build.sha === sha)
              .map(({ key, state }) => ({ key, name: 'release', state, url: `https://ci.example.test/${key}` })),
          ),
      ],
      ['GET', `${repo}/tags/*`, ([name = '']) => said(tags.has(name) ? { displayId: name, latestCommit: tags.get(name) } : undefined)],
      [
        'POST',
        `${git}/tags`,
        (_, sent) => {
          tags.set(textOf(sent, 'name'), textOf(sent, 'startPoint'))
          return said({ displayId: textOf(sent, 'name') })
        },
      ],
      ['DELETE', `${git}/tags/*`, ([name = '']) => (tags.delete(name) ? { status: 204 } : NOT_THERE)],
    ],
    {
      ready: (id) => void open(`althar/ready-${id}`, 'Retry refunds', '', false),
      startRun: (tag) => report(tag, 'INPROGRESS'),
      failedRun: (tag) => report(tag, 'FAILED'),
    },
  )
}
