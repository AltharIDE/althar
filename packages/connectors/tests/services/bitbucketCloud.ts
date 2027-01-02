import { field, NOT_THERE, said, type Service, serving, shaOf, textOf } from './service'

/** A pull request as Bitbucket holds one, with whether its branch's merge queue has it. */
interface Pull {
  readonly id: number
  readonly source: string
  title: string
  readonly description: string
  draft: boolean
  merged: boolean
  queued: boolean
}

interface Pipeline {
  readonly build: number
  readonly tag: string
  /** Paused on a manual step, failed, or under way. */
  readonly state: 'paused' | 'failed' | 'running'
}

const YOU = { uuid: '{you}', nickname: 'you', display_name: 'You', type: 'user' }
const AT = '2026-10-01T09:00:00.000000+00:00'
const WEB = 'https://bitbucket.org/meridian/api'

/** A field of a field of what was sent. */
const within = (sent: Parameters<typeof field>[0], ...names: ReadonlyArray<string>): string => {
  const [first = '', ...rest] = names
  const found = rest.reduce<unknown>(
    (one, name) => (typeof one === 'object' && one !== null ? Reflect.get(one, name) : undefined),
    field(sent, first),
  )
  return typeof found === 'string' ? found : ''
}

/**
 * Bitbucket Cloud with one repository, meridian/api: its pull requests, its
 * tags, Downloads and pipelines. With `queue`, its main branch merges through
 * a merge queue.
 */
export const bitbucketCloudService = (options: { readonly queue?: boolean } = {}): Service => {
  const pulls: Array<Pull> = []
  const comments: Array<string> = []
  const tags = new Map<string, string>()
  const downloads = new Set<string>()
  const pipelines: Array<Pipeline> = []
  let head = shaOf('main')

  const open = (source: string, title: string, description: string, draft: boolean) => {
    const pull: Pull = { id: pulls.length + 1, source, title, description, draft, merged: false, queued: false }
    pulls.push(pull)
    return pull
  }
  const pullAnswer = (pull: Pull) => ({
    id: pull.id,
    title: pull.title,
    description: pull.description,
    state: pull.merged ? 'MERGED' : 'OPEN',
    draft: pull.draft,
    // Bitbucket names a head by its first twelve characters.
    source: { branch: { name: pull.source }, commit: { hash: shaOf(pull.source).slice(0, 12) }, repository: { full_name: 'meridian/api' } },
    destination: { branch: { name: 'main' }, commit: { hash: head.slice(0, 12) } },
    author: YOU,
    reviewers: [],
    links: { html: { href: `${WEB}/pull-requests/${pull.id}` } },
    updated_on: AT,
  })
  const pullAt = (id: unknown) => pulls.find((pull) => pull.id === Number(id))
  const read = (id: unknown) => {
    const pull = pullAt(id)
    return said(pull && pullAnswer(pull))
  }
  const commentAnswer = (raw: string, at: number) => ({
    id: at + 1,
    content: { raw },
    user: YOU,
    updated_on: AT,
    links: { html: { href: `${WEB}/pull-requests/1#comment-${at + 1}` } },
  })
  const tagAnswer = (name: string) => (tags.has(name) ? { name, target: { hash: tags.get(name) } } : undefined)
  const pipelineAnswer = (pipeline: Pipeline) => ({
    uuid: `{${pipeline.build}}`,
    build_number: pipeline.build,
    state: {
      paused: { name: 'IN_PROGRESS', stage: { name: 'PAUSED' } },
      failed: { name: 'COMPLETED', result: { name: 'FAILED' } },
      running: { name: 'IN_PROGRESS', stage: { name: 'RUNNING' } },
    }[pipeline.state],
    target: { type: 'pipeline_ref_target', ref_type: 'tag', ref_name: pipeline.tag, commit: { hash: tags.get(pipeline.tag) } },
  })
  const start = (tag: string, state: Pipeline['state']) => void pipelines.unshift({ build: pipelines.length + 1, tag, state })

  const repo = '/repositories/meridian/api'
  return serving(
    { apiUrl: 'https://api.bitbucket.org/2.0', webUrl: 'https://bitbucket.org' },
    [
      ['GET', '/user', () => said(YOU)],
      ['GET', '/user/workspaces', () => said({ values: [{ workspace: { slug: 'meridian', name: 'Meridian' } }] })],
      ['GET', '/workspaces/meridian/members/*', () => said({ user: YOU })],
      [
        'GET',
        '/repositories/meridian',
        () => said({ values: [{ full_name: 'meridian/api', is_private: true, updated_on: AT, links: { html: { href: WEB } } }] }),
      ],
      [
        'GET',
        repo,
        () => said({ uuid: '{api}', full_name: 'meridian/api', name: 'api', mainbranch: { name: 'main' }, links: { html: { href: WEB } } }),
      ],
      [
        'GET',
        '/user/workspaces/meridian/permissions/repositories',
        () => said({ values: [{ permission: 'write', repository: { full_name: 'meridian/api' } }] }),
      ],
      [
        'GET',
        `${repo}/refs/branches/*`,
        () => said({ merge_strategies: ['merge_commit', 'squash'], default_merge_strategy: 'merge_commit', target: { hash: head } }),
      ],
      [
        'GET',
        `${repo}/pullrequests`,
        (_, sent) => {
          const asked = new URL(sent.url).searchParams.get('q') ?? ''
          return said({ values: pulls.filter((pull) => asked.includes(`source.branch.name = "${pull.source}"`)).map(pullAnswer) })
        },
      ],
      [
        'POST',
        `${repo}/pullrequests`,
        (_, sent) => {
          const pull = open(
            within(sent, 'source', 'branch', 'name'),
            textOf(sent, 'title'),
            textOf(sent, 'description'),
            field(sent, 'draft') === true,
          )
          return said(pullAnswer(pull), 201)
        },
      ],
      ['GET', `${repo}/pullrequests/*`, ([id]) => read(id)],
      [
        'PUT',
        `${repo}/pullrequests/*`,
        ([id], sent) => {
          const pull = pullAt(id)
          if (pull !== undefined) Object.assign(pull, { title: textOf(sent, 'title'), draft: field(sent, 'draft') === true })
          return read(id)
        },
      ],
      [
        'POST',
        `${repo}/pullrequests/*/merge`,
        ([id]) => {
          const pull = pullAt(id)
          if (pull !== undefined && options.queue === true) pull.queued = true
          else if (pull !== undefined) {
            pull.merged = true
            head = shaOf(`merged ${pull.id}`)
          }
          return read(id)
        },
      ],
      ['GET', `${repo}/pullrequests/*/diffstat`, () => said({ values: [{ lines_added: 1, lines_removed: 0 }] })],
      ['GET', `${repo}/pullrequests/*/activity`, () => said({ values: [] })],
      ['GET', `${repo}/pullrequests/*/comments`, () => said({ values: comments.map(commentAnswer) })],
      [
        'POST',
        `${repo}/pullrequests/*/comments`,
        (_, sent) => {
          comments.push(within(sent, 'content', 'raw'))
          return said(commentAnswer(comments.at(-1) ?? '', comments.length - 1), 201)
        },
      ],
      ['GET', `${repo}/merge-queues`, () => said({ values: options.queue === true ? [{ uuid: '{queue}', state: 'ACTIVE' }] : [] })],
      ['GET', `${repo}/merge-queues/*/queue/*`, ([, id]) => said(pullAt(id)?.queued === true ? { status: 'QUEUED' } : undefined)],
      [
        'DELETE',
        `${repo}/merge-queues/*/queue/*`,
        ([, id]) => {
          const pull = pullAt(id)
          if (pull !== undefined) pull.queued = false
          return { status: 204 }
        },
      ],
      [
        'GET',
        `${repo}/commit/*/statuses`,
        () => said({ values: [{ key: 'test', name: 'test', state: 'SUCCESSFUL', url: 'https://ci.example.test/1' }] }),
      ],
      ['GET', `${repo}/merge-base/*`, ([both = '']) => said({ hash: both.split('..')[1] })],
      [
        'GET',
        `${repo}/commit/*`,
        ([ref = '']) => {
          const hash = ref === 'main' ? head : tags.get(ref)
          return said(hash === undefined ? undefined : { hash })
        },
      ],
      ['GET', `${repo}/refs/tags/*`, ([name = '']) => said(tagAnswer(name))],
      [
        'POST',
        `${repo}/refs/tags`,
        (_, sent) => {
          tags.set(textOf(sent, 'name'), within(sent, 'target', 'hash'))
          return said(tagAnswer(textOf(sent, 'name')), 201)
        },
      ],
      ['DELETE', `${repo}/refs/tags/*`, ([name = '']) => (tags.delete(name) ? { status: 204 } : NOT_THERE)],
      ['GET', `${repo}/downloads`, () => said({ values: [...downloads].map((name) => ({ name, size: 3 })) })],
      [
        'POST',
        `${repo}/downloads`,
        (_, sent) => {
          const name = /filename="([^"]+)"/.exec(Buffer.from(sent.bytes ?? new Uint8Array()).toString('latin1'))?.[1]
          if (name !== undefined) downloads.add(name)
          return { status: 201 }
        },
      ],
      [
        'GET',
        `${repo}/pipelines`,
        (_, sent) => {
          const asked = new URL(sent.url).searchParams.get('target.ref_name')
          return said({ values: pipelines.filter(({ tag }) => tag === asked).map(pipelineAnswer) })
        },
      ],
      [
        'GET',
        `${repo}/pipelines/*`,
        ([build]) => {
          const pipeline = pipelines.find((one) => one.build === Number(build))
          return said(pipeline && pipelineAnswer(pipeline))
        },
      ],
      [
        'POST',
        `${repo}/pipelines`,
        (_, sent) => {
          start(within(sent, 'target', 'ref_name'), 'running')
          return said({}, 201)
        },
      ],
      [
        'GET',
        `${repo}/pipelines/*/steps`,
        () =>
          said({
            values: [
              { uuid: '{build}', name: 'build', state: { name: 'COMPLETED', result: { name: 'SUCCESSFUL' } }, trigger: null },
              { uuid: '{release}', name: 'release', state: { name: 'PENDING' }, trigger: { type: 'pipeline_step_trigger_manual' } },
            ],
          }),
      ],
    ],
    {
      ready: (id) => void open(`althar/ready-${id}`, 'Retry refunds', '', false),
      startRun: (tag) => start(tag, 'paused'),
      failedRun: (tag) => start(tag, 'failed'),
    },
  )
}
