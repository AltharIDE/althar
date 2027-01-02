import type { Scenario, Step } from '../src/index'

const token = 'made-up-for-a-test'
const connects: Step = { call: 'ConnectToken', with: { product: 'github', token }, keep: 'connection' }
const REMOTE = 'https://github.test/kestrel/api.git'

/** A push to the harness's host that is refused, of this branch, until `takes`. */
const refuses = (branch: string) => ({ git: ['config', 'receive.hideRefs', `refs/heads/${branch}`], at: '$made.kestrel' }) as const
const takes = { git: ['config', '--unset-all', 'receive.hideRefs'], at: '$made.kestrel' } as const

const api = (path: ReadonlyArray<string>) => ({ connectionId: '$connection.id', path }) as const
type From = ReturnType<typeof api> | { readonly url: string } | { readonly connectionId: string; readonly path: ReadonlyArray<string> }
const clones = (from: From, folder?: string) =>
  ({ call: 'CloneRepository', with: { grant: '$place.grant', from, ...(folder === undefined ? {} : { folder }) } }) as const

type At = { readonly projectId: string; readonly repositoryId: string } | { readonly grant: string }
type Owner = { readonly id: string; readonly name: string; readonly kind: 'organization' | '$owners.0.kind' }
const ME: Owner = { id: '$owners.0.id', name: '$owners.0.name', kind: '$owners.0.kind' }
const puts = (at: At, name: string, owner: Owner = ME) =>
  ({ call: 'PublishRepository', with: { at, connectionId: '$connection.id', owner, name, private: true } }) as const
const ofProject = (repositoryId: string) => ({ projectId: '$project.id', repositoryId })

const makes = (branch: string, repositoryId = '$repositories.0.id') =>
  ({ call: 'CreateBranch', with: { projectId: '$project.id', repositoryId, branch } }) as const

/** Repositories brought onto this computer from a code host, put on one, and given a branch there. */
export const hosting: ReadonlyArray<Scenario> = [
  {
    name: 'a repository cloned from its host, by its path and by its URL, into a folder of its own',
    seed: 'opened',
    folders: {
      kestrel: { git: 'committed', files: { 'README.md': '# api\n' }, branches: ['next'] },
      place: { files: { 'taken/note.md': 'mine\n', 'empty/': '' } },
    },
    steps: [
      connects,
      { call: 'GrantWorkspaceFolder', with: { path: '$made.place' }, keep: 'place' },
      { ...clones(api(['kestrel', 'api'])), command: 'cloned', keep: 'cloned' },
      { ...clones(api(['kestrel', 'api'])), command: 'cloned' },
      { ...clones(api(['kestrel', 'api'])), refused: true },
      { ...clones({ url: ` ${REMOTE} ` }, 'again') },
      { ...clones({ url: 'git@github.test:kestrel/api.git' }, 'empty') },
      { ...clones({ url: REMOTE }, 'taken'), refused: true },
      { ...clones({ url: REMOTE }, '../up'), refused: true },
      { ...clones({ url: REMOTE }, '.'), refused: true },
      { ...clones({ url: REMOTE }, ''), refused: true },
      { ...clones(api(['kestrel', 'none'])), refused: true },
      { ...clones({ url: 'https://github.test/kestrel/none' }), refused: true },
      { ...clones({ url: '/nowhere/at/all' }), refused: true },
      { ...clones({ url: 'https://127.0.0.1:1/sam/tools.git' }), refused: true },
      { ...clones({ connectionId: 'conn_missing', path: ['kestrel', 'api'] }), refused: true },
      { byHand: [{ move: '$made.kestrel', to: '$made.place/gone' }] },
      // What a clone that failed made goes, and the place is as it was.
      { ...clones(api(['kestrel', 'api']), 'later'), refused: true },
      { byHand: [{ move: '$made.place/gone', to: '$made.kestrel' }] },
      { ...clones(api(['kestrel', 'api']), 'later') },
      { call: 'OpenProject', with: { grant: '$cloned.grant' }, keep: 'project' },
      { call: 'GetRepositories', with: { projectId: '$project.id' } },
    ],
  },
  {
    name: 'a repository only here put on a code host, and again once a push that failed can go',
    seed: 'opened',
    folders: {
      app: { git: 'committed', files: { 'README.md': '# app\n' } },
      tools: { git: 'committed', files: { 'README.md': '# tools\n' } },
      elsewhere: { git: 'committed', remotes: { upstream: '/nowhere/at/all.git' } },
      kestrel: { git: 'started' },
    },
    steps: [
      connects,
      { call: 'ListRepositoryOwners', with: { connectionId: '$connection.id' }, keep: 'owners' },
      { byHand: [{ git: ['config', 'receive.denyCurrentBranch', 'ignore'], at: '$made.kestrel' }, refuses('main')] },
      { call: 'GrantWorkspaceFolder', with: { path: '$made.app' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      { ...puts(ofProject('repo_missing'), 'app'), refused: true },
      { call: 'PublishRepository', with: { ...puts(ofProject('app'), 'app').with, connectionId: 'conn_missing' }, refused: true },
      { ...puts(ofProject('app'), 'app', { id: 'kestrel', name: 'Kestrel', kind: 'organization' }), refused: true },
      // Made there, and not pushed: its remote stays.
      { ...puts(ofProject('app'), 'app'), refused: true },
      { byHand: [takes] },
      // The harness's host is a folder, which names no host: a remote as a host has one.
      { ...puts(ofProject('app'), 'app'), refused: true },
      { call: 'ListHostRepositories', with: { connectionId: '$connection.id' }, keep: 'there' },
      { byHand: [{ git: ['remote', 'set-url', 'origin', 'https://github.test/you/app.git'], at: '$made.app' }] },
      { ...puts(ofProject('app'), 'app'), command: 'put there' },
      { ...puts(ofProject('app'), 'app'), command: 'put there' },
      { ...puts(ofProject('app'), 'app'), refused: true },
      { call: 'GetRepositories', with: { projectId: '$project.id' } },
      { call: 'GrantWorkspaceFolder', with: { path: '$made.tools' }, keep: 'tools' },
      { ...puts({ grant: '$tools.grant' }, 'app'), refused: true },
      { byHand: [{ git: ['switch', '-q', '-c', 'work/one'], at: '$made.tools' }] },
      { ...puts({ grant: '$tools.grant' }, 'tools') },
      { call: 'GrantWorkspaceFolder', with: { path: '$made.elsewhere' }, keep: 'elsewhere' },
      { ...puts({ grant: '$elsewhere.grant' }, 'elsewhere'), refused: true },
    ],
  },
  {
    name: 'a branch made on the host from a list that hasn’t it, one there already left as it is',
    seed: 'opened',
    folders: {
      shop: {},
      'shop/api': { git: 'committed', files: { 'README.md': '# api\n' }, remotes: { origin: REMOTE } },
      'shop/web': { git: 'committed', files: { 'README.md': '# web\n' } },
      kestrel: { git: 'committed', files: { 'README.md': '# api, there\n' }, branches: ['next'] },
    },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.shop' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      { call: 'GetRepositories', with: { projectId: '$project.id' }, keep: 'repositories' },
      { ...makes('release/1'), refused: true },
      connects,
      { ...makes('release/1'), command: 'made' },
      { ...makes('release/1'), command: 'made' },
      { ...makes(' refs/heads/release/2 ') },
      { byHand: [{ git: ['commit', '-q', '--allow-empty', '-m', 'Further'], at: '$made.kestrel' }] },
      makes('next'),
      makes('release/3'),
      { ...makes('not a name'), refused: true },
      { ...makes('-x'), refused: true },
      { ...makes('  '), refused: true },
      { ...makes('release/4', 'repo_missing'), refused: true },
      { ...makes('release/4', '$repositories.1.id'), refused: true },
      { byHand: [refuses('held')] },
      { ...makes('held'), refused: true },
      { host: [{ act: 'fail', method: 'repository', reason: 'unreachable' }] },
      { ...makes('release/5'), refused: true },
      { call: 'GetRepositories', with: { projectId: '$project.id' } },
    ],
  },
]
