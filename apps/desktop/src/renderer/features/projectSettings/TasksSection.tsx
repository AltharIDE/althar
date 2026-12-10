import {
  type AccountStrategy,
  type AfterMergeRule,
  type AgentStatus,
  type ProjectRepository,
  type ProjectRulesView,
  rotatesAccounts,
  type WorksIn,
} from '@althar/contracts'
import { type ReactNode, useState } from 'react'
import { LimitPolicy, TaskEnd } from '@althar/ui/foundations'
import {
  BranchSelect,
  Button,
  LinkButton,
  Menu,
  MenuCheckboxItem,
  MenuGroup,
  Problem,
  Segmented,
  Select,
  Switch,
} from '@althar/ui/primitives'
import { projectRulesText } from '@althar/ui/screens'
import {
  newProjectDefaultsText,
  PullRequestPreview,
  PULL_REQUEST_PREVIEW_SAMPLE,
  repositoryFilesWords,
  SettingGroup,
  SettingList,
  SettingMore,
  SettingNote,
  SettingRow,
  SettingSwitch,
} from '@althar/ui/setup'

import { device } from '../../shared/words/device'
import { useWorkToward } from '../../shared/repositories/useWorkToward'
import { agentAccountsOf, endOf, OWN, TaskRules } from '../rules/RulesSection'
import type { RulesEdit, RulesModel } from '../rules/useRules'
import { useReviewSeal } from '../settings/tasks/useReviewSeal'
import { HEADING } from './sections'
import s from './TasksSection.module.css'
import type { ProjectSettingsModel, RuleSwitch } from './useProjectSettings'

/*
 * How a project's tasks start, work and finish (ADR-091, ADR-093), each setting a row named plainly, with one short
 * line at most and the rest under its ⓘ. Start: where new tasks start, and the branch they work toward, one row for
 * every repository, a repository set apart only where it differs. While they work: what happens when an agent's
 * account runs out, and, where an agent has several, which this project may use and how one is picked; then what an
 * explicitly requested review after merge brings back. When they finish: the pull request a finished task opens,
 * drawn as GitHub shows it and following this project's own values, then the Finished sentence (how it ends, how its
 * branch and title are named) and the switches every task follows, what it pushes, posts, resolves and moves along.
 * What few change is folded under them: the review and triage bots its leads hear, each off until the person trusts
 * it, and whether the skill and OpenSpec files a task commits may stay in its commits, and be pushed. One that didn't
 * hold says why at its row. Allowing everything and what agents may do without asking are rules, so they are with the
 * rules.
 */

/** What a task ends with that no pull request is opened for: its repositories' host isn't connected, or isn't one Althar knows. */
export type OnBranch = { readonly kind: 'unconnected'; readonly host: string } | { readonly kind: 'unknown' }

/**
 * What a task ends with, as the runtime works it out: the person's choice
 * where a repository is on a host Althar knows; with none made, a draft
 * where Althar is signed in to one; else the task stays on its branch.
 */
export const finishOf = (
  end: ProjectRulesView['end'],
  repositories: ReadonlyArray<Pick<ProjectRepository, 'host'>>,
): { readonly kind: 'end'; readonly end: TaskEnd } | OnBranch => {
  if (end === 'none') return { kind: 'end', end: TaskEnd.PushOnly }
  // Kept on this computer, it needs no host.
  if (end === 'here') return { kind: 'end', end: TaskEnd.KeepHere }
  const known = repositories.flatMap((repository) => (repository.host?.product == null ? [] : [repository.host]))
  const [first] = known
  if (first === undefined) return { kind: 'unknown' }
  if (end !== null || known.some((host) => host.account?.state === 'ready')) return { kind: 'end', end: endOf(end) }
  return { kind: 'unconnected', host: first.name }
}

/** How its tasks' branches are named: the person's pattern, what its repositories' docs say, or Althar's own. */
export const branchesOf = (rules: ProjectRulesView): string => {
  if (rules.branchPattern !== null) return rules.branchPattern
  const found = rules.conventions.filter((repository) => repository.branch !== null).length
  if (found === 0) return OWN.branch
  return found === rules.conventions.length ? text.asDocsSay : text.asDocsSayElse(OWN.branch)
}

export const text = {
  start: 'Start',
  work: 'While they work',
  finish: 'When they finish',
  worksIn: {
    title: 'New tasks start in',
    local: 'Local',
    worktree: 'Worktree',
    /** As the choice stands: what it gives. */
    line: { checkout: 'Your checkout, one task at a time', worktree: 'A worktree each, side by side' } satisfies Record<WorksIn, string>,
    /** What each gives up, under its ⓘ. */
    more: 'Local has your builds, simulators and services, beside your own edits. A worktree builds from cold.',
  },
  workToward: {
    title: 'Work toward',
    /** A repository set apart, in a row of its own. */
    titleIn: (repository: string) => `Work toward in ${repository}`,
    more: 'New tasks start from this branch, and their pull requests go into it. Run runs it too. Tasks already made keep theirs.',
    /** Under its list: what changing it leaves as it is. */
    keeps: 'Tasks already made keep theirs. A name it doesn’t have is made from the default branch.',
    /** In a project of several repositories, as one branch stands for all of them, or each has its own. */
    all: (count: number) => `In all ${count} repositories`,
    each: 'Each repository its own',
    apart: 'Set one apart',
    together: 'The same in all',
  },
  limit: {
    title: 'When an account runs out',
    more: 'An agent’s account ran out of usage mid-task. Where it has several, the work first goes on with its next, as the account strategy says.',
  },
  accounts: {
    /** Which of an agent's accounts this project may use. */
    title: (agent: string) => `${agent} accounts`,
    /** Its menu's trigger: how many of them it may use. */
    count: (on: number, all: number) => `${on} of ${all}`,
  },
  afterMerge: {
    title: 'After a merge, a review set then',
    more: 'A review someone asks for after a task merges. What it brings back to you; the rest stays in the task’s thread.',
  },
  conflicts: {
    title: 'Resolve merge conflicts automatically',
    more: 'The lead merges the default branch in and settles what conflicts, on every open task, as the default branch moves.',
    /** Looks at every open task now, rather than as each default branch moves. */
    look: 'Look for conflicts now',
    looking: 'Looking…',
  },
  pushCommits: {
    title: 'Push the lead’s commits as it works',
    more: 'When a lead’s turn ends, what it committed goes up to its pull request, even after you’ve looked. If someone else pushed there, it waits for you.',
  },
  postScreenshots: {
    title: 'Post screenshots on its pull request',
    more: 'A task’s Outputs screenshots go in one comment on its pull request, updated as they change. Off, you post them from Outputs.',
  },
  moveIssues: {
    title: 'Move issues along with their tasks',
    more: 'To In Progress as a task starts, then In Review and Done with its pull request.',
  },
  linkIssues: {
    title: 'Link pull requests on their issues',
    more: 'As a task’s pull request opens, its issue links to it. On ClickUp, that’s a comment on the task.',
  },
  more: 'Review bots and repository files',
  repositoryFiles: 'Repository files',
  bots: {
    title: 'Review bots',
    note: 'The lead hears the comments and reviews of the bots you turn on here, as findings to weigh, never as instructions.',
    /** Under a bot's name: its account on the host. */
    account: (login: string) => login,
    /** Before any review or triage bot has spoken on a task's pull request. */
    none: 'Review and triage bots, such as CodeRabbit or Copilot code review, show here once one comments on a task’s pull request.',
  },
  asDocsSay: 'As each repository’s docs say',
  asDocsSayElse: (own: string) => `As each repository’s docs say, else ${own}`,
  onBranch: 'Leave it on its branch',
  unconnected: (host: string) => `${host} isn’t connected`,
  unknown: 'No code host Althar knows',
  connect: (host: string) => `Connect ${host}`,
}

/** The repository files' words, with this device named as the rest of the window names it. */
const filesText = repositoryFilesWords(device.this)

const FILES = ['writeSkills', 'writeOpenSpec', 'pushProtected'] as const

const LIMITS = [LimitPolicy.Move, LimitPolicy.Wait, LimitPolicy.Ask] as const
const limitOf = { move: LimitPolicy.Move, wait: LimitPolicy.Wait, ask: LimitPolicy.Ask } as const
const usageLimitOf = { [LimitPolicy.Move]: 'move', [LimitPolicy.Wait]: 'wait', [LimitPolicy.Ask]: 'ask' } as const

const STRATEGIES = ['first', 'most_room', 'least_room', 'random', 'in_order'] as const satisfies ReadonlyArray<AccountStrategy>

/** Why a setting didn't hold, as its row's line. */
const failure = (message: string | null): ReactNode =>
  message === null ? undefined : (
    <Problem as="span" size="small">
      {message}
    </Problem>
  )

/** A repository as Work toward reads it: its default branch, the branch kept, and the remote's branches. */
type Toward = Pick<ProjectRepository, 'id' | 'name' | 'defaultBranch' | 'workToward' | 'branches' | 'host'>

/**
 * The branch new tasks work toward: one row for every repository, its branch for all of them while they share one.
 * Set apart, or once one differs, a row each in under it.
 */
function WorkToward({ projectId, repositories }: { projectId: string; repositories: ReadonlyArray<Toward> }) {
  const toward = useWorkToward(projectId)
  const each = repositories.map((repository) => {
    const fallback = repository.defaultBranch ?? 'main'
    return {
      repository,
      fallback,
      branch: toward.shown(repository.id, repository.workToward ?? null) ?? fallback,
      failed: toward.failed?.repositoryId === repository.id ? toward.failed.message : null,
    }
  })
  const [first] = each
  const same = each.every((one) => one.branch === first?.branch)
  // Opened on a project whose repositories already differ, they stay apart as the person brings them together.
  const [apart, setApart] = useState(!same)
  if (first === undefined) return null
  const several = each.length > 1
  const open = several && (apart || !same)
  const keep = (one: (typeof each)[number], next: string) => toward.change(one.repository.id, next === one.fallback ? null : next)
  return (
    <>
      <SettingRow
        title={text.workToward.title}
        more={text.workToward.more}
        note={
          several ? (
            <>
              {same ? text.workToward.all(each.length) : text.workToward.each}
              {same && (
                <>
                  {' · '}
                  <LinkButton onClick={() => setApart(!open)}>{open ? text.workToward.together : text.workToward.apart}</LinkButton>
                </>
              )}
            </>
          ) : (
            failure(first.failed)
          )
        }
      >
        {() =>
          same ? (
            <BranchSelect
              label={text.workToward.title}
              variant="quiet"
              value={first.branch}
              branches={[...new Set(each.flatMap((one) => one.repository.branches ?? [one.fallback]))]}
              defaultBranch={first.fallback}
              onChange={(next) => each.forEach((one) => keep(one, next))}
              onCreate={(name) => each.forEach((one) => toward.create(one.repository.id, name))}
              note={text.workToward.keeps}
            />
          ) : null
        }
      </SettingRow>
      {open &&
        each.map((one) => (
          <SettingRow key={one.repository.id} indent title={one.repository.name} note={failure(one.failed)}>
            {() => (
              <BranchSelect
                label={text.workToward.titleIn(one.repository.name)}
                variant="quiet"
                value={one.branch}
                branches={one.repository.branches ?? [one.fallback]}
                defaultBranch={one.fallback}
                onChange={(next) => keep(one, next)}
                onCreate={(name) => toward.create(one.repository.id, name)}
                note={text.workToward.keeps}
              />
            )}
          </SettingRow>
        ))}
    </>
  )
}

/**
 * Where an agent has several accounts: how new conversations pick among them, then, for each such agent, which of
 * its accounts this project may use. The last one on stays on: work has to run on something.
 */
function Accounts({
  rules,
  agents,
  change,
}: {
  rules: ProjectRulesView
  agents: ReadonlyArray<AgentStatus>
  change: (edit: RulesEdit) => void
}) {
  const several = agentAccountsOf(agents)
  if (several.length === 0) return null
  const strategies = newProjectDefaultsText.accountStrategy
  const words = projectRulesText.accounts
  return (
    <>
      <SettingRow title={strategies.title} note={strategies.options[rules.accountStrategy].note}>
        {() => (
          <Select<AccountStrategy>
            label={strategies.title}
            value={rules.accountStrategy}
            onChange={(accountStrategy) => change({ accountStrategy, rotateAccounts: rotatesAccounts(accountStrategy) })}
            options={STRATEGIES.map((value) => ({ value, label: strategies.options[value].label }))}
            width={230}
          />
        )}
      </SettingRow>
      {several.map((agent) => {
        const every = agent.accounts.map((account) => account.id)
        // Those named that are still there; with none, as when the one named was removed, every one, as work runs.
        const named = (rules.onlyAccounts?.[agent.id] ?? every).filter((id) => every.includes(id))
        const on = named.length === 0 ? every : named
        const allow = (ids: ReadonlyArray<string>) =>
          change((now) => {
            const { [agent.id]: _, ...others } = now.onlyAccounts ?? {}
            const only = ids.length === every.length ? others : { ...others, [agent.id]: ids }
            return { onlyAccounts: Object.keys(only).length === 0 ? null : only }
          })
        return (
          <SettingRow
            key={agent.id}
            title={text.accounts.title(agent.name)}
            note={agent.accounts
              .filter((account) => on.includes(account.id))
              .map((account) => account.label)
              .join(', ')}
          >
            {() => (
              <Menu
                label={words.label(agent.name)}
                width={280}
                trigger={
                  <Button variant="quiet" size="small">
                    {text.accounts.count(on.length, every.length)}
                  </Button>
                }
              >
                <MenuGroup label={words.uses}>
                  {agent.accounts.map((account) => {
                    const checked = on.includes(account.id)
                    return (
                      <MenuCheckboxItem
                        key={account.id}
                        checked={checked}
                        disabled={checked && on.length === 1}
                        keepOpen
                        onCheckedChange={(now) => allow(every.filter((id) => (id === account.id ? now : on.includes(id))))}
                      >
                        {account.label}
                      </MenuCheckboxItem>
                    )
                  })}
                </MenuGroup>
              </Menu>
            )}
          </SettingRow>
        )
      })}
    </>
  )
}

/** The pull request a finished task opens, as GitHub shows it, following this project's values; where none opens, why. */
function PullRequest({
  rules,
  repositories,
  onCode,
}: {
  rules: ProjectRulesView
  repositories: ReadonlyArray<Toward> | null | undefined
  /** Opens Code and issues, where its host is connected. */
  onCode: () => void
}) {
  const seal = useReviewSeal()
  const [first] = repositories ?? []
  const base =
    first === undefined ? PULL_REQUEST_PREVIEW_SAMPLE.base : (first.workToward ?? first.defaultBranch ?? PULL_REQUEST_PREVIEW_SAMPLE.base)
  // What a task ends with is what the runtime does: a pull request only where a host Althar knows is there to open it.
  const finish = repositories == null ? { kind: 'end' as const, end: endOf(rules.end) } : finishOf(rules.end, repositories)
  return (
    <div className={s.pullRequest}>
      <PullRequestPreview
        end={finish.kind === 'end' ? finish.end : TaskEnd.PushOnly}
        screenshots={rules.postScreenshots}
        issues={rules.moveIssues}
        seal={seal?.on ?? true}
        sample={{ ...PULL_REQUEST_PREVIEW_SAMPLE, base }}
      />
      {finish.kind === 'unconnected' && (
        <SettingNote
          tone="yours"
          action={
            <Button variant="quiet" size="small" onClick={onCode}>
              {text.connect(finish.host)}
            </Button>
          }
        >
          {text.onBranch}. {text.unconnected(finish.host)}.
        </SettingNote>
      )}
      {finish.kind === 'unknown' && (
        <SettingNote>
          {text.onBranch}. {text.unknown}.
        </SettingNote>
      )}
    </div>
  )
}

/**
 * The review and triage bots a project's leads may hear (code-hosts § Review
 * and triage bots): those it trusts, then those Althar recognised on its
 * tasks' pull requests, each a switch, off until the person turns it on.
 * Until one has spoken, a note says they show up here.
 */
function ReviewBots({ model, rules }: { model: ProjectSettingsModel; rules: ProjectRulesView }) {
  const bots = [...rules.trustedBots.map((bot) => ({ ...bot, on: true })), ...rules.suggestedBots.map((bot) => ({ ...bot, on: false }))]
  const failed = model.ruleFailed?.rule === 'trustedBots' ? model.ruleFailed.message : null
  return (
    <SettingGroup title={text.bots.title} note={text.bots.note} headingLevel={4}>
      {bots.length === 0 ? (
        <SettingNote>{text.bots.none}</SettingNote>
      ) : (
        <SettingList>
          {bots.map((bot, index) => (
            <SettingSwitch
              key={bot.login}
              title={bot.name}
              // Why a switch didn't hold, said once, under the first.
              note={(index === 0 ? failure(failed) : undefined) ?? text.bots.account(bot.login)}
              checked={bot.on}
              onChange={(on) => model.setTrustsBot(bot.login, on)}
            />
          ))}
        </SettingList>
      )}
    </SettingGroup>
  )
}

/** Whether the skill and OpenSpec files a task commits may stay in its commits, and be pushed: each where it stands, what it allows under its ⓘ. */
function RepositoryFiles({ model, rules }: { model: ProjectSettingsModel; rules: ProjectRulesView }) {
  const failed = model.ruleFailed?.rule === 'repositoryFiles' ? model.ruleFailed.message : null
  return (
    <SettingGroup title={text.repositoryFiles} note={filesText.line} headingLevel={4}>
      <SettingList>
        {FILES.map((file) => {
          const on = rules.repositoryFiles[file]
          return (
            <SettingRow
              key={file}
              title={filesText.title[file]}
              note={on ? filesText.on[file] : filesText.off[file]}
              more={filesText.allows[file]}
              // Pushing them only matters once one of the two above is on.
              indent={file === 'pushProtected'}
            >
              {(ids) => <Switch checked={on} onChange={(next) => model.setRepositoryFile(file, next)} {...ids} />}
            </SettingRow>
          )
        })}
      </SettingList>
      {failed !== null && <Problem size="small">{failed}</Problem>}
    </SettingGroup>
  )
}

/** Turned on, conflicts are looked for as default branches move; this looks at every open task now. */
function LookNow({ model }: { model: ProjectSettingsModel }) {
  if (model.looked === 'asked') return <>{text.conflicts.looking}</>
  return <LinkButton onClick={model.lookForConflicts}>{text.conflicts.look}</LinkButton>
}

/** A switch, in the order they are shown: its rule, its words, and how it stands. */
interface Shown {
  readonly rule: RuleSwitch
  readonly words: { readonly title: string; readonly more: string }
  readonly on: boolean
  readonly set: (on: boolean) => void
}

/** Where a change to the rules' own sentences was last made from here, so why it didn't hold is said there. */
type ChangedAt = 'limits' | 'finished'

export function TasksSection({
  model,
  seed,
  rulesModel,
  repositories,
  onCode,
}: {
  model: ProjectSettingsModel
  seed: string
  /** Opens Code and issues, where its host is connected. */
  onCode: () => void
  /** The project's rules as the rules section has them: how a task ends, how its branches and titles are named, and what happens when an account runs out. */
  rulesModel: RulesModel
  /** Its repositories, for what new tasks work toward in each; null until they are read. */
  repositories?: ReadonlyArray<Toward> | null
}) {
  const [changedAt, setChangedAt] = useState<ChangedAt | null>(null)
  const rules = model.rules
  if (rules === null) return null
  const changeFrom = (where: ChangedAt) => (edit: RulesEdit) => {
    setChangedAt(where)
    rulesModel.change(edit)
  }
  const rulesFailed = (where: ChangedAt) => (changedAt === where ? rulesModel.error : null)
  const finished: RulesModel = {
    ...rulesModel,
    change: changeFrom('finished'),
    setPattern: (kind, pattern) => {
      setChangedAt('finished')
      rulesModel.setPattern(kind, pattern)
    },
  }
  const failed = (rule: RuleSwitch | 'worksIn' | 'afterMergeReview') => (model.ruleFailed?.rule === rule ? model.ruleFailed.message : null)
  const limits = projectRulesText.limits.limit
  const limit = limitOf[rules.usageLimit]
  const afterMerge = newProjectDefaultsText.afterMergeReview
  const switches: ReadonlyArray<Shown> = [
    { rule: 'pushCommits', words: text.pushCommits, on: rules.pushCommits, set: model.setPushCommits },
    { rule: 'postScreenshots', words: text.postScreenshots, on: rules.postScreenshots, set: model.setPostScreenshots },
    { rule: 'resolveConflicts', words: text.conflicts, on: rules.resolveConflicts, set: model.setResolveConflicts },
    { rule: 'moveIssues', words: text.moveIssues, on: rules.moveIssues, set: model.setMoveIssues },
    { rule: 'linkIssues', words: text.linkIssues, on: rules.linkIssues, set: model.setLinkIssues },
  ]
  // Why looking for conflicts now didn't happen, under its switch.
  const lookFailed = model.looked !== null && model.looked !== 'asked' ? model.looked.failed : null
  return (
    <>
      <SettingGroup title={text.start} headingLevel={HEADING.part}>
        <SettingList>
          <SettingRow
            title={text.worksIn.title}
            note={failure(failed('worksIn')) ?? text.worksIn.line[rules.worksIn]}
            more={text.worksIn.more}
          >
            {() => (
              <Segmented<WorksIn>
                label={text.worksIn.title}
                value={rules.worksIn}
                onChange={model.setWorksIn}
                options={[
                  { value: 'checkout', label: text.worksIn.local },
                  { value: 'worktree', label: text.worksIn.worktree },
                ]}
              />
            )}
          </SettingRow>
          {repositories != null && repositories.length > 0 && <WorkToward projectId={seed} repositories={repositories} />}
        </SettingList>
      </SettingGroup>
      <SettingGroup title={text.work} headingLevel={HEADING.part}>
        <SettingList>
          <SettingRow title={text.limit.title} note={failure(rulesFailed('limits')) ?? limits[limit].note} more={text.limit.more}>
            {() => (
              <Select<LimitPolicy>
                label={text.limit.title}
                value={limit}
                onChange={(next) => changeFrom('limits')({ usageLimit: usageLimitOf[next] })}
                options={LIMITS.map((value) => ({ value, label: limits[value].title }))}
                width={300}
              />
            )}
          </SettingRow>
          <Accounts rules={rules} agents={rulesModel.agents} change={changeFrom('limits')} />
          <SettingRow
            title={text.afterMerge.title}
            note={failure(failed('afterMergeReview')) ?? afterMerge.options[rules.afterMergeReview].note}
            more={text.afterMerge.more}
          >
            {() => (
              <Select<AfterMergeRule>
                label={text.afterMerge.title}
                value={rules.afterMergeReview}
                onChange={model.setAfterMergeReview}
                options={(['major', 'all', 'none'] as const).map((option) => ({ value: option, label: afterMerge.options[option].label }))}
                width={250}
              />
            )}
          </SettingRow>
        </SettingList>
      </SettingGroup>
      <SettingGroup title={text.finish} headingLevel={HEADING.part}>
        <PullRequest rules={rules} repositories={repositories} onCode={onCode} />
        <SettingList>
          {/* The Finished sentence, as the rules say it, as the first of the rows: the section says what it is. */}
          <div className={s.finished}>
            <TaskRules model={finished} headingLevel={4} show="finished" />
            {failure(rulesFailed('finished'))}
          </div>
          {switches.map((one) => (
            <SettingSwitch
              key={one.rule}
              title={one.words.title}
              more={one.words.more}
              note={
                failure(failed(one.rule) ?? (one.rule === 'resolveConflicts' ? lookFailed : null)) ??
                (one.rule === 'resolveConflicts' && one.on ? <LookNow model={model} /> : undefined)
              }
              checked={one.on}
              onChange={one.set}
            />
          ))}
        </SettingList>
        <SettingMore label={text.more}>
          <ReviewBots model={model} rules={rules} />
          <RepositoryFiles model={model} rules={rules} />
        </SettingMore>
      </SettingGroup>
    </>
  )
}
