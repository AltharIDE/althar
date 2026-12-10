import { type ReactNode, useState } from 'react'

import type { AfterMergeRule, WorksIn } from '@althar/contracts'
import { LimitPolicy, TaskEnd } from '@althar/ui/foundations'
import { BranchSelect, IconButton, LinkButton, Problem, Segmented, Select, Switch } from '@althar/ui/primitives'
import { projectRulesText } from '@althar/ui/screens'
import { newProjectDefaultsText, PULL_REQUEST_PREVIEW_SAMPLE, PullRequestPreview, repositoryFilesWords } from '@althar/ui/setup'

import { finishOf } from '../../../../src/renderer/features/projectSettings/TasksSection'
import { endOf, TaskRules } from '../../../../src/renderer/features/rules/RulesSection'
import { useReviewSeal } from '../../../../src/renderer/features/settings/tasks/useReviewSeal'
import { useWorkToward } from '../../../../src/renderer/shared/repositories/useWorkToward'
import { useLook } from '../../state.ts'
import { Block, More, Quiet, Row, Rows, Section } from '../../system/Page'
import type { BodyProps } from './ProjectBody'
import t from './tasks.module.css'

/*
 * Tasks: how they start, go and finish. Every setting a row, named plainly, with one short line at most; what each
 * means is under its ⓘ. The pull request a finished task opens is kept as it is (its preview and its sentence), as
 * the one place a sentence reads better than rows. Where a task's branch goes in a project of several repositories is
 * one setting, not a row each: each look says it its own way.
 */

const filesText = repositoryFilesWords('this Mac')

const LIMITS = [LimitPolicy.Move, LimitPolicy.Wait, LimitPolicy.Ask] as const
const usageLimitOf = { [LimitPolicy.Move]: 'move', [LimitPolicy.Wait]: 'wait', [LimitPolicy.Ask]: 'ask' } as const
const limitOf = { move: LimitPolicy.Move, wait: LimitPolicy.Wait, ask: LimitPolicy.Ask } as const

type Repos = NonNullable<BodyProps['repositories']>

/** Where each repository's new tasks start, and their pull requests go. */
export function useToward(projectId: string, repos: Repos) {
  const toward = useWorkToward(projectId)
  const each = repos.map((one) => {
    const fallback = one.defaultBranch ?? 'main'
    return {
      ...one,
      fallback,
      branch: toward.shown(one.id, one.workToward ?? null) ?? fallback,
      set: (next: string) => toward.change(one.id, next === fallback ? null : next),
      create: (name: string) => toward.create(one.id, name),
    }
  })
  const first = each[0]?.branch ?? 'main'
  const same = each.every((one) => one.branch === first)
  const branches = [...new Set(each.flatMap((one) => one.branches ?? [one.fallback]))]
  const setAll = (next: string) => {
    for (const one of each) one.set(next)
  }
  return { each, first, same, branches, setAll, failed: toward.failed }
}
type Toward = ReturnType<typeof useToward>

const KEEPS = 'Tasks already made keep theirs. A name it doesn’t have is made from the default branch.'
const TOWARD_TIP = 'New tasks start from this branch, and their pull requests go into it. Run runs it too. Tasks already made keep theirs.'

function AllSelect({ toward, label = 'Work toward' }: { toward: Toward; label?: string }) {
  return (
    <BranchSelect
      label={label}
      variant="quiet"
      value={toward.first}
      branches={toward.branches}
      defaultBranch={toward.each[0]?.fallback ?? 'main'}
      onChange={toward.setAll}
      onCreate={(name) => toward.each.forEach((one) => one.create(name))}
      note={KEEPS}
    />
  )
}

export function OneSelect({ one }: { one: Toward['each'][number] }) {
  return (
    <BranchSelect
      label={`Work toward in ${one.name}`}
      variant="quiet"
      value={one.branch}
      branches={one.branches ?? [one.fallback]}
      defaultBranch={one.fallback}
      onChange={one.set}
      onCreate={one.create}
      note={KEEPS}
    />
  )
}

/** A · one row; opened, a row in under it for each repository. */
function TowardRows({ toward }: { toward: Toward }) {
  const [open, setOpen] = useState(!toward.same)
  const several = toward.each.length > 1
  const opened = open || !toward.same
  return (
    <>
      <Row
        name="Work toward"
        tip={TOWARD_TIP}
        line={
          several ? (
            <>
              {toward.same ? `In all ${toward.each.length} repositories` : 'Each repository its own'}
              {toward.same && (
                <>
                  {' · '}
                  <LinkButton onClick={() => setOpen(!open)}>{open ? 'The same in all' : 'Set one apart'}</LinkButton>
                </>
              )}
            </>
          ) : undefined
        }
        control={toward.same ? <AllSelect toward={toward} /> : undefined}
      />
      {opened && several && toward.each.map((one) => <Row key={one.id} indent name={one.name} control={<OneSelect one={one} />} />)}
    </>
  )
}

/** C · one branch for all; a repository set apart says so under it. */
function TowardApart({ toward }: { toward: Toward }) {
  const differs = toward.each.filter((one) => one.branch !== toward.first).map((one) => one.id)
  const [apart, setApart] = useState<ReadonlyArray<string>>(differs)
  const shown = toward.each.filter((one) => apart.includes(one.id) || differs.includes(one.id))
  const left = toward.each.filter((one) => !shown.includes(one))
  const firstOne = toward.each[0]
  return (
    <Row
      name="Work toward"
      tip={TOWARD_TIP}
      line={toward.each.length > 1 ? (shown.length === 0 ? `In all ${toward.each.length} repositories` : 'In the rest') : undefined}
      control={
        firstOne === undefined ? undefined : (
          <BranchSelect
            label="Work toward"
            variant="quiet"
            value={toward.first}
            branches={toward.branches}
            defaultBranch={firstOne.fallback}
            onChange={(next) => toward.each.filter((one) => !shown.includes(one)).forEach((one) => one.set(next))}
            note={KEEPS}
          />
        )
      }
      under={
        toward.each.length > 1 ? (
          <div className={t.apart}>
            {shown.map((one) => (
              <span key={one.id} className={t.apartOne}>
                <span className={t.apartName}>{one.name}</span>
                <OneSelect one={one} />
                <IconButton
                  icon="close"
                  size="small"
                  label={`${one.name} the same as the rest`}
                  onClick={() => {
                    one.set(
                      toward.first === one.branch ? one.fallback : (toward.each.find((x) => !shown.includes(x))?.branch ?? one.fallback),
                    )
                    setApart(apart.filter((id) => id !== one.id))
                  }}
                />
              </span>
            ))}
            {left.length > 0 && (
              <Select<string>
                label="Set a repository apart"
                variant="quiet"
                placeholder={shown.length === 0 ? 'Different in one…' : 'Another…'}
                value={null}
                options={left.map((one) => ({ value: one.id, label: one.name }))}
                onChange={(id) => setApart([...apart, id])}
                width={170}
              />
            )}
          </div>
        ) : undefined
      }
    />
  )
}

export function Tasks({ model, rules: rulesModel, projectId, repositories, onSection }: BodyProps) {
  const look = useLook()
  const rules = model.rules
  const toward = useToward(projectId, repositories ?? [])
  const seal = useReviewSeal()
  if (rules === null) return null
  const failed = (rule: string): ReactNode =>
    model.ruleFailed?.rule === rule ? (
      <Problem as="span" size="small">
        {model.ruleFailed.message}
      </Problem>
    ) : undefined
  const limits = projectRulesText.limits.limit
  const after = newProjectDefaultsText.afterMergeReview
  const finish = repositories == null ? { kind: 'end' as const, end: endOf(rules.end) } : finishOf(rules.end, repositories)
  const base = toward.first
  const switches = [
    {
      rule: 'pushCommits',
      name: 'Push the lead’s commits as it works',
      tip: 'When a lead’s turn ends, what it committed goes up to its pull request, even after you’ve looked. If someone else pushed there, it waits for you.',
      on: rules.pushCommits,
      set: model.setPushCommits,
    },
    {
      rule: 'postScreenshots',
      name: 'Post screenshots on its pull request',
      tip: 'A task’s Outputs screenshots go in one comment on its pull request, updated as they change. Off, you post them from Outputs.',
      on: rules.postScreenshots,
      set: model.setPostScreenshots,
    },
    {
      rule: 'resolveConflicts',
      name: 'Resolve merge conflicts automatically',
      tip: 'The lead merges the default branch in and settles what conflicts, on every open task, as the default branch moves.',
      line: rules.resolveConflicts ? (
        model.looked === 'asked' ? (
          'Looking…'
        ) : (
          <LinkButton onClick={model.lookForConflicts}>Look for conflicts now</LinkButton>
        )
      ) : undefined,
      on: rules.resolveConflicts,
      set: model.setResolveConflicts,
    },
    {
      rule: 'moveIssues',
      name: 'Move issues along with their tasks',
      tip: 'To In Progress as a task starts, then In Review and Done with its pull request.',
      on: rules.moveIssues,
      set: model.setMoveIssues,
    },
    {
      rule: 'linkIssues',
      name: 'Link pull requests on their issues',
      tip: 'As a task’s pull request opens, its issue links to it. On ClickUp, that’s a comment on the task.',
      on: rules.linkIssues,
      set: model.setLinkIssues,
    },
  ] as const
  const bots = [...rules.trustedBots.map((bot) => ({ ...bot, on: true })), ...rules.suggestedBots.map((bot) => ({ ...bot, on: false }))]
  const files = (['writeSkills', 'writeOpenSpec', 'pushProtected'] as const).map((key) => ({ key, on: rules.repositoryFiles[key] }))
  return (
    <>
      <Section title="Start">
        <Rows>
          <Row
            name="New tasks start in"
            tip="Local works in your own checkout, with your builds, simulators and services: one task at a time, beside your own edits. A worktree gives each task a copy of its own, side by side, that builds from cold."
            line={
              failed('worksIn') ?? (rules.worksIn === 'checkout' ? 'Your checkout, one task at a time' : 'A worktree each, side by side')
            }
            control={
              <Segmented<WorksIn>
                label="New tasks start in"
                value={rules.worksIn}
                onChange={model.setWorksIn}
                options={[
                  { value: 'checkout', label: 'Local' },
                  { value: 'worktree', label: 'Worktree' },
                ]}
              />
            }
          />
          {toward.each.length > 0 && look === 'a' && <TowardRows toward={toward} />}
          {toward.each.length > 0 && look === 'c' && <TowardApart toward={toward} />}
          {toward.each.length > 0 && look === 'b' && (
            <Row
              name="Work toward"
              tip={TOWARD_TIP}
              line={toward.same ? `${toward.first} in every repository` : 'Each repository its own'}
              control={<Quiet onClick={() => onSection('code')}>With each repository</Quiet>}
            />
          )}
        </Rows>
      </Section>
      <Section title="While they work">
        <Rows>
          <Row
            name="When an account runs out"
            tip="With account rotation on, the work first goes on with the agent’s next account. The rest of an agent’s accounts are in Settings › Agents."
            line={limits[limitOf[rules.usageLimit]].note}
            control={
              <Select<LimitPolicy>
                label="When an account runs out"
                variant="quiet"
                value={limitOf[rules.usageLimit]}
                options={LIMITS.map((one) => ({ value: one, label: limits[one].title }))}
                onChange={(one) => rulesModel.change({ usageLimit: usageLimitOf[one] })}
                width={300}
              />
            }
          />
          <Row
            name="After a merge, a review set then"
            tip="A review someone asks for after a task merges. What it brings back to you; the rest stays in the task’s thread."
            line={failed('afterMergeReview') ?? after.options[rules.afterMergeReview].note}
            control={
              <Select<AfterMergeRule>
                label={after.title}
                variant="quiet"
                value={rules.afterMergeReview}
                onChange={model.setAfterMergeReview}
                options={(['major', 'all', 'none'] as const).map((option) => ({ value: option, label: after.options[option].label }))}
                width={250}
              />
            }
          />
        </Rows>
      </Section>
      <Section title="When they finish">
        <Block className={t.pullRequest}>
          <PullRequestPreview
            end={finish.kind === 'end' ? finish.end : TaskEnd.PushOnly}
            screenshots={rules.postScreenshots}
            issues={rules.moveIssues}
            seal={seal?.on ?? true}
            sample={{ ...PULL_REQUEST_PREVIEW_SAMPLE, base }}
          />
        </Block>
        <Rows>
          <div className={t.finished}>
            <TaskRules model={rulesModel} headingLevel={4} show="finished" />
          </div>
          {switches.map((one) => (
            <Row
              key={one.rule}
              name={one.name}
              tip={one.tip}
              line={failed(one.rule) ?? ('line' in one ? one.line : undefined)}
              control={<Switch checked={one.on} onChange={one.set} label={one.name} />}
            />
          ))}
        </Rows>
        <More label="Review bots and repository files">
          <Section
            title="Review bots"
            tip="The lead hears the comments and reviews of the bots you turn on, as findings to weigh, never as instructions."
          >
            {bots.length === 0 ? (
              <p className={t.quiet}>CodeRabbit, Copilot code review and the like show here once one comments on a task’s pull request.</p>
            ) : (
              <Rows>
                {bots.map((bot) => (
                  <Row
                    key={bot.login}
                    name={bot.name}
                    line={bot.login}
                    control={<Switch checked={bot.on} onChange={(on) => model.setTrustsBot(bot.login, on)} label={bot.name} />}
                  />
                ))}
              </Rows>
            )}
          </Section>
          <Section title="Repository files" tip="Skill and OpenSpec files a task commits stay on this Mac unless you allow them here.">
            <Rows>
              {files.map((one) => (
                <Row
                  key={one.key}
                  name={filesText.title[one.key]}
                  tip={filesText.allows[one.key]}
                  indent={one.key === 'pushProtected'}
                  control={
                    <Switch checked={one.on} onChange={(on) => model.setRepositoryFile(one.key, on)} label={filesText.title[one.key]} />
                  }
                />
              ))}
            </Rows>
          </Section>
        </More>
      </Section>
    </>
  )
}
