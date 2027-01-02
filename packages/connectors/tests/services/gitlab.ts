import { field, NOT_THERE, said, type Service, serving, shaOf, textOf } from './service'

/** A merge request as GitLab holds one, with whether it is on its merge train, or merges once its pipeline passes. */
interface Request {
  readonly iid: number
  readonly source: string
  title: string
  readonly description: string
  merged: boolean
  waits: boolean
}

interface Pipeline {
  readonly id: number
  readonly ref: string
  status: string
  /** The jobs it waits on: GitLab says who may give one only by refusing it. */
  readonly manual: Set<number>
}

const YOU = { id: 5, username: 'you', name: 'You', bot: false }
const AT = '2026-10-01T09:00:00.000Z'
const WEB = 'https://gitlab.com/meridian/api'

/**
 * GitLab with one project, meridian/api: its merge requests, the tags,
 * releases and pipelines of its CI, and an issue. With `trains`, its default
 * branch merges through merge trains; without, a merge request merges once
 * its pipeline passes, where that is asked.
 */
export const gitlabService = (options: { readonly trains?: boolean } = {}): Service => {
  const requests: Array<Request> = []
  const notes: Array<{ readonly id: number; body: string }> = []
  const tags = new Map<string, string>()
  const releases = new Map<string, string>()
  const pipelines: Array<Pipeline> = []
  const drafts: Array<{ readonly id: number; readonly note: string }> = []
  let head = shaOf('main')

  const open = (source: string, title: string, description: string) => {
    const request: Request = { iid: requests.length + 1, source, title, description, merged: false, waits: false }
    requests.push(request)
    return request
  }
  const requestAnswer = (request: Request) => ({
    id: 900 + request.iid,
    iid: request.iid,
    title: request.title,
    description: request.description,
    web_url: `${WEB}/-/merge_requests/${request.iid}`,
    state: request.merged ? 'merged' : 'opened',
    draft: request.title.startsWith('Draft:'),
    source_branch: request.source,
    target_branch: 'main',
    source_project_id: 7,
    target_project_id: 7,
    sha: shaOf(request.source),
    author: YOU,
    changes_count: '1',
    detailed_merge_status: 'mergeable',
    has_conflicts: false,
    merge_when_pipeline_succeeds: request.waits,
    head_pipeline: null,
    updated_at: AT,
    diff_refs: { base_sha: head, head_sha: shaOf(request.source), start_sha: head },
  })
  const requestAt = (iid: unknown) => requests.find((request) => request.iid === Number(iid))
  const read = (iid: unknown) => {
    const request = requestAt(iid)
    return said(request && requestAnswer(request))
  }
  const noteAnswer = (note: { readonly id: number; readonly body: string }) => ({
    ...note,
    author: YOU,
    created_at: AT,
    updated_at: AT,
    system: false,
  })
  const tagAnswer = (name: string) => (tags.has(name) ? { name, commit: { id: tags.get(name) } } : undefined)
  const releaseAnswer = (tag: string) =>
    releases.has(tag) ? { tag_name: tag, name: releases.get(tag), _links: { self: `${WEB}/-/releases/${tag}` } } : undefined
  const pipelineAnswer = (pipeline: Pipeline) => ({
    id: pipeline.id,
    ref: pipeline.ref,
    sha: tags.get(pipeline.ref) ?? null,
    status: pipeline.status,
    web_url: `${WEB}/-/pipelines/${pipeline.id}`,
  })
  const pipelineAt = (id: unknown) => pipelines.find((pipeline) => pipeline.id === Number(id))
  const issue = {
    id: 31,
    iid: 31,
    title: 'Rate-limit refunds like charges',
    description: 'They skip it.',
    web_url: `${WEB}/-/issues/31`,
    state: 'opened',
    assignees: [YOU],
    labels: ['payments'],
    references: { full: 'meridian/api#31' },
    created_at: AT,
    updated_at: AT,
  }
  const listed = { path_with_namespace: 'meridian/api', visibility: 'private', last_activity_at: AT, web_url: WEB }

  /** Merges one at the head given, or, asked to wait, once its pipeline passes. */
  const merge = (iid: unknown, sha: string, waits: boolean) => {
    const request = requestAt(iid)
    if (request === undefined || sha !== shaOf(request.source))
      return said({ message: 'SHA does not match HEAD of source branch: a newer commit' }, 409)
    if (waits) request.waits = true
    else {
      request.merged = true
      head = shaOf(`merged ${request.iid}`)
    }
    return said(requestAnswer(request))
  }

  const project = '/projects/*'
  return serving(
    { apiUrl: 'https://gitlab.com/api/v4', webUrl: 'https://gitlab.com' },
    [
      ['GET', '/user', () => said(YOU)],
      ['GET', '/version', () => said({ version: '18.4.1' })],
      ['GET', '/projects', () => said([listed])],
      [
        'POST',
        'https://gitlab.com/api/graphql',
        (_, sent) =>
          said({
            data: textOf(sent, 'query').includes('CREATE_PROJECTS')
              ? { currentUser: { groups: { nodes: [{ fullPath: 'meridian', fullName: 'Meridian' }], pageInfo: { hasNextPage: false } } } }
              : { project: { mergeRequest: { diffStatsSummary: { additions: 1, deletions: 0, fileCount: 1 } } } },
          }),
      ],
      [
        'GET',
        project,
        () =>
          said({
            id: 7,
            path_with_namespace: 'meridian/api',
            default_branch: 'main',
            web_url: WEB,
            merge_method: 'merge',
            squash_option: 'default_off',
            merge_trains_enabled: options.trains === true,
            permissions: { project_access: { access_level: 40 }, group_access: null },
          }),
      ],
      ['GET', `${project}/members/all/*`, () => said({ access_level: 40 })],
      [
        'GET',
        `${project}/merge_requests`,
        (_, sent) => said(requests.filter((one) => one.source === new URL(sent.url).searchParams.get('source_branch')).map(requestAnswer)),
      ],
      [
        'POST',
        `${project}/merge_requests`,
        (_, sent) => {
          const source = textOf(sent, 'source_branch')
          if (requests.some((request) => request.source === source))
            return said({ message: ['Another open merge request already exists for this source branch: !1'] }, 409)
          return said(requestAnswer(open(source, textOf(sent, 'title'), textOf(sent, 'description'))), 201)
        },
      ],
      ['GET', `${project}/merge_requests/*`, ([, iid]) => read(iid)],
      [
        'PUT',
        `${project}/merge_requests/*`,
        ([, iid], sent) => {
          const request = requestAt(iid)
          if (request !== undefined) request.title = textOf(sent, 'title')
          return read(iid)
        },
      ],
      ['PUT', `${project}/merge_requests/*/merge`, ([, iid], sent) => merge(iid, textOf(sent, 'sha'), field(sent, 'auto_merge') === true)],
      ['POST', `${project}/merge_trains/merge_requests/*`, ([, iid], sent) => merge(iid, textOf(sent, 'sha'), true)],
      [
        'POST',
        `${project}/merge_requests/*/cancel_merge_when_pipeline_succeeds`,
        ([, iid]) => {
          const request = requestAt(iid)
          if (request !== undefined) request.waits = false
          return read(iid)
        },
      ],
      [
        'GET',
        `${project}/merge_requests/*/discussions`,
        () => said(notes.map((note) => ({ id: `thread-${note.id}`, individual_note: true, notes: [noteAnswer(note)] }))),
      ],
      [
        'POST',
        `${project}/merge_requests/*/notes`,
        (_, sent) => {
          const note = { id: notes.length + 1, body: textOf(sent, 'body') }
          notes.push(note)
          return said(noteAnswer(note), 201)
        },
      ],
      [
        'PUT',
        `${project}/merge_requests/*/notes/*`,
        ([, , id], sent) => {
          const note = notes.find((note) => note.id === Number(id))
          if (note !== undefined) note.body = textOf(sent, 'body')
          return said(note && noteAnswer(note))
        },
      ],
      ['GET', `${project}/merge_requests/*/draft_notes`, () => said(drafts)],
      [
        'POST',
        `${project}/merge_requests/*/draft_notes`,
        (_, sent) => {
          drafts.push({ id: drafts.length + 1, note: textOf(sent, 'note') })
          return said(drafts.at(-1), 201)
        },
      ],
      [
        'POST',
        `${project}/merge_requests/*/draft_notes/bulk_publish`,
        () => {
          for (const { note } of drafts.splice(0)) notes.push({ id: notes.length + 1, body: note })
          return { status: 204 }
        },
      ],
      ['POST', `${project}/uploads`, () => said({ url: '/uploads/66dbcd21/contract.png' }, 201)],
      ['GET', `${project}/repository/commits/*/statuses`, () => said([])],
      ['GET', `${project}/repository/commits/*/merge_requests`, () => said([])],
      ['GET', `${project}/repository/branches/*`, () => said({ commit: { id: head } })],
      ['GET', `${project}/repository/merge_base`, (_, sent) => said({ id: new URL(sent.url).searchParams.getAll('refs[]')[1] })],
      [
        'GET',
        `${project}/repository/commits/*`,
        ([, ref = '']) => {
          const id = ref === 'main' ? head : tags.get(ref)
          return said(id === undefined ? undefined : { id })
        },
      ],
      ['GET', `${project}/repository/tags/*`, ([, name = '']) => said(tagAnswer(name))],
      [
        'POST',
        `${project}/repository/tags`,
        (_, sent) => {
          const name = textOf(sent, 'tag_name')
          tags.set(name, textOf(sent, 'ref'))
          return said(tagAnswer(name), 201)
        },
      ],
      ['DELETE', `${project}/repository/tags/*`, ([, name = '']) => (tags.delete(name) ? { status: 204 } : NOT_THERE)],
      ['GET', `${project}/releases/*`, ([, tag = '']) => said(releaseAnswer(tag))],
      [
        'POST',
        `${project}/releases`,
        (_, sent) => {
          const tag = textOf(sent, 'tag_name')
          releases.set(tag, textOf(sent, 'name'))
          return said(releaseAnswer(tag), 201)
        },
      ],
      [
        'GET',
        `${project}/pipelines`,
        (_, sent) => said(pipelines.filter((one) => one.ref === new URL(sent.url).searchParams.get('ref')).map(pipelineAnswer)),
      ],
      [
        'GET',
        `${project}/pipelines/*`,
        ([, id]) => {
          const pipeline = pipelineAt(id)
          return said(pipeline && pipelineAnswer(pipeline))
        },
      ],
      [
        'GET',
        `${project}/pipelines/*/jobs`,
        ([, id]) =>
          said(
            [...(pipelineAt(id)?.manual ?? [])].map((job) => ({
              id: job,
              name: job === 1 ? 'publish' : 'ship',
              web_url: `${WEB}/-/jobs/${job}`,
            })),
          ),
      ],
      [
        'GET',
        `${project}/deployments`,
        () =>
          said([
            { id: 41, environment: { name: 'release' }, deployable: { id: 1 } },
            { id: 42, environment: { name: 'production' }, deployable: { id: 2 } },
          ]),
      ],
      [
        'POST',
        `${project}/deployments/*/approval`,
        ([, id]) => {
          if (id !== '41') return said({ message: 'You are not authorized to approve this deployment' }, 403)
          for (const pipeline of pipelines) pipeline.manual.delete(1)
          return said({ status: 'approved' }, 201)
        },
      ],
      [
        'POST',
        `${project}/pipelines/*/retry`,
        ([, id]) => {
          const pipeline = pipelineAt(id)
          if (pipeline !== undefined) pipeline.status = 'running'
          return said(pipeline && pipelineAnswer(pipeline), 201)
        },
      ],
      ['GET', `${project}/issues/*`, () => said(issue)],
      ['GET', '/issues', () => said([issue])],
      ['POST', `${project}/issues/*/notes`, () => said({ id: 70 }, 201)],
    ],
    {
      ready: (iid) => void open(`althar/ready-${iid}`, 'Retry refunds', ''),
      startRun: (ref) => void pipelines.push({ id: pipelines.length + 1, ref, status: 'manual', manual: new Set([1, 2]) }),
      failedRun: (ref) => void pipelines.push({ id: pipelines.length + 1, ref, status: 'failed', manual: new Set() }),
    },
  )
}
