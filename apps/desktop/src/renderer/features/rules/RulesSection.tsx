import { type ComponentProps, useEffect, useRef, useState } from 'react'

import { type AgentStatus, type CommandRule, fillPattern, type ProjectRulesView, rotatesAccounts } from '@althar/contracts'
import { LimitPolicy, PermissionPolicy, RuleKind, RulePlace, TaskEnd, unreachable } from '@althar/ui/foundations'
import { Button, IconButton, Problem, Select, type SelectOption } from '@althar/ui/primitives'
import { type AskKind, type AskPlace, ProjectTaskRules, projectRulesText } from '@althar/ui/screens'
import {
  SettingDrill,
  SettingFigures,
  SettingGroup,
  SettingItem,
  SettingItems,
  SettingList,
  SettingRow,
  SettingSwitch,
} from '@althar/ui/setup'

import { PartPending, pendingText } from '../../shared/window/Pending'
import { HEADING } from '../projectSettings/sections'
import { type CommandAdded, CommandComposer } from './CommandComposer'
import {
  askPlaceOf,
  commandId,
  isExact,
  KINDS,
  listsWith,
  listsWithAsk,
  placeOf,
  sandboxEdited,
  withCommand,
  withDecision,
} from './ruleLists'
import s from './Rules.module.css'
import { countOf, type SandboxKind, SandboxList } from './SandboxList'
import type { RulesModel } from './useRules'

/*
 * A project's rules (ADR-013): what its agents do on their own. Every rule is a row with the same control, never a
 * sentence: what an agent wants to do, on the left; Ask me, Go ahead or Never, on the right, in the order a request
 * meets them (ADR-018), and what happens to anything else. While everything is allowed, the rows give way to what still
 * asks, what can't be undone (ADR-097). Commands with a rule of their own are a list under them, added through a
 * composer that opens in place of the page. The sandbox is named for what it means (what runs with full access, the
 * sites reached without asking), each a count that opens in place to its list. The last 14 days are a line of
 * figures at the foot. Above them, what agents may do that isn't a request the rules sort: reaching the web.
 *
 * How a task ends and is named, and what a usage limit does with the accounts work runs on, are the rules too, but
 * the project's Tasks say them (TaskRules, below).
 */

const t = projectRulesText

export const text = {
  mayTitle: 'Agents may',
  reachWeb: {
    title: 'Reach the web',
    /** The trade-off stays in sight. */
    line: 'Pages could steer a lead into sending private code in a URL.',
    more: 'Search and read websites without asking. Outside pull request reviews stay offline. From new sessions on.',
  },
  allowAll: {
    title: 'Do anything without asking',
    more: (project: string) => `${t.allowAll.note(project)} Your commands’ own rules hold too.`,
    line: 'Only what can’t be undone asks',
  },
  wantsTitle: 'An agent wants to',
  asksTitle: 'What still asks',
  checked: `Each is checked as an agent asks, in every task of this project, from its next request on. ${t.fixed}`,
  /** What an agent may want to do, named as a person would. */
  kinds: {
    [RuleKind.DefaultBranch]: 'Push to the default branch',
    [RuleKind.ForcePush]: 'Force push',
    [RuleKind.ManyBranches]: 'Push every branch, tags, or a pattern',
    [RuleKind.DeleteBranch]: 'Delete other branches',
    [RuleKind.Deploy]: 'Deploy or publish',
    [RuleKind.Outside]: 'Write outside the task’s folder',
    [RuleKind.Speak]: 'Post for you',
  } satisfies Record<(typeof KINDS)[number], string>,
  /** While everything is allowed, what still asks: what can't be undone, in three kinds. */
  asks: {
    history: {
      name: 'Rewrite or remove git history',
      more: 'Pushing to the default branch, force pushes, pushing many branches or tags, and deleting other branches.',
    },
    publish: { name: 'Deploy or publish', more: `Catches ${t.kinds[RuleKind.Deploy].catches.join(', ')}.` },
    speak: { name: 'Post for you', more: `Catches ${t.kinds[RuleKind.Speak].catches.join(', ')}.` },
  } satisfies Record<AskKind, { name: string; more: string }>,
  place: { ask: 'Ask me', allow: 'Go ahead', never: 'Never', rest: 'As anything else' },
  rest: {
    name: 'Anything else',
    mode: {
      [PermissionPolicy.Rules]: 'Go ahead',
      [PermissionPolicy.Coordinator]: 'Coordinator decides',
      [PermissionPolicy.Ask]: 'Ask me',
    },
  },
  commands: {
    title: 'Commands',
    more: 'A command with a rule of its own, matched by how it starts (or the whole line, where it says so). Never and Ask me come before Go ahead.',
    add: 'Add a command',
    none: 'No command has a rule of its own.',
    exact: 'The whole line',
    remove: (pattern: string) => `Take out ${pattern}`,
    composer: 'New command',
  },
  sandbox: {
    title: 'Outside the sandbox',
    more: 'Agents work in a sandbox: it keeps them to the task’s folder, and asks before anything leaves it. What’s here goes past it from the start, without asking; everything else meets the rules above.',
    commands: {
      name: 'Full access',
      more: 'These commands run outside the sandbox, as if you ran them: with all of this Mac and the network. However they’re started, npx vite as vite.',
    },
    hosts: { name: 'Sites without asking', more: 'Agents reach these from the sandbox without asking. Any other site asks first.' },
    /** While anything else asks, the sites ask too: they go in only while the rules let the rest through. */
    held: (count: string) => `${count}, asking while anything else does`,
    show: 'Show',
  },
  tally: {
    title: 'Last 14 days',
    asked: (allowed: number) => `asked you, ${allowed} allowed`,
    refused: (around: number) => `refused, ${around} done another way`,
    most: (kind: string, times: number) => `Most refused: ${kind.toLowerCase()}, ${times} ${times === 1 ? 'time' : 'times'}.`,
  },
  back: 'Rules',
  /** The task names are shown for: its key from the project's name. */
  example: (project: string) => {
    const letters = project
      .replace(/[^a-z]/gi, '')
      .slice(0, 3)
      .toUpperCase()
    return {
      key: `${letters.length < 2 ? 'PROJ' : letters}-128`,
      slug: 'fix-login',
      title: 'Fix login',
    }
  },
}

/** One width for every rule's select, so their values stand in one column. */
const SELECT = 168

type Mode = ProjectRulesView['permissions']
const MODES: ReadonlyArray<Mode> = ['rules', 'coordinator', 'ask']
const POLICY = { rules: PermissionPolicy.Rules, coordinator: PermissionPolicy.Coordinator, ask: PermissionPolicy.Ask } as const

const DECISIONS: ReadonlyArray<SelectOption<CommandRule['decision']>> = [
  { value: 'ask', label: text.place.ask },
  { value: 'allow', label: text.place.allow },
  { value: 'never', label: text.place.never },
]

/** Commands in the order they're checked: Never, then Ask me, then Go ahead; each by its words. */
const RANK: Record<CommandRule['decision'], number> = { never: 0, ask: 1, allow: 2 }
const inOrder = (commands: ProjectRulesView['commands']) =>
  commands.toSorted((a, b) => RANK[a.decision] - RANK[b.decision] || a.pattern.localeCompare(b.pattern))

/**
 * Where a kind sits, as its row picks it. Left to the rest, it goes ahead while the rest does, so it reads Go ahead;
 * while the rest asks or is the coordinator's, it reads as the rest, and can go back there.
 */
const pickedOf = (rules: ProjectRulesView, kind: RuleKind): RulePlace => {
  const place = placeOf(rules, kind)
  return place === RulePlace.Rest && rules.permissions === 'rules' ? RulePlace.Allow : place
}
const placesFor = (rules: ProjectRulesView): ReadonlyArray<SelectOption<RulePlace>> => [
  { value: RulePlace.Ask, label: text.place.ask },
  { value: RulePlace.Allow, label: text.place.allow },
  { value: RulePlace.Never, label: text.place.never },
  ...(rules.permissions === 'rules' ? [] : [{ value: RulePlace.Rest, label: text.place.rest }]),
]

/** What a tally counts, by its name. */
const kindName = (kind: string) =>
  (t.kinds as Partial<Record<string, { name: string }>>)[kind]?.name ?? (t.tally.names as Partial<Record<string, string>>)[kind] ?? kind

/** How each kind went, in words, for under the figures' ⓘ. */
const tallyWords = (tally: ProjectRulesView['tally']) =>
  tally.length === 0
    ? t.tally.none
    : tally
        .flatMap((one) => {
          const said = [
            ...(one.asked > 0 ? [t.tally.asked(one.asked, one.allowed)] : []),
            ...(one.refused > 0 ? [t.tally.refused(one.refused, one.workedAround)] : []),
          ]
          return said.length === 0 ? [] : [`${kindName(one.kind)}: ${said.join('; ')}.`]
        })
        .join(' ')

/** What is opened in place of the page: a sandbox list, or a command being added. */
type Opened = SandboxKind | 'add'

export function RulesSection({ model }: { model: RulesModel }) {
  const { rules } = model
  const [open, setOpen] = useState<Opened | null>(null)
  // The command just added, lit a moment where it landed.
  const [fresh, setFresh] = useState<string | null>(null)
  // Back on the page, the focus goes to what opened what was open.
  const openers = useRef<Partial<Record<Opened, HTMLButtonElement | null>>>({})
  const closed = useRef<Opened | null>(null)
  // What was lit has been seen once something else opens: back on the page, it stays as it is.
  const opening = (what: Opened) => {
    setFresh(null)
    setOpen(what)
  }
  const close = () => {
    closed.current = open
    setOpen(null)
  }
  useEffect(() => {
    if (open !== null || closed.current === null) return
    openers.current[closed.current]?.focus()
    closed.current = null
  }, [open])
  if (rules === null)
    return (
      <>
        {model.error !== null && <Problem className={s.error}>{model.error}</Problem>}
        <PartPending label={pendingText.page} />
      </>
    )
  const problem = model.error !== null && <Problem className={s.error}>{model.error}</Problem>

  const sandboxChange = (list: SandboxKind, value: string, to: 'add' | 'remove') =>
    model.change((now) => ({ sandbox: { [list]: sandboxEdited(now.sandbox.edits[list], value, to) } }))
  const addCommand = ({ place, typed, match }: CommandAdded) => {
    // Said at once against the rules shown; kept against the rules as they are when it is saved.
    const added = withCommand(rules, place, typed, match)
    close()
    if (added === null || 'problem' in added) return
    model.change((now) => {
      const again = withCommand(now, place, typed, match)
      return again === null || 'problem' in again ? null : { commands: again.commands }
    })
    const rule = added.commands.at(-1)
    if (rule !== undefined) setFresh(commandId(rule))
  }

  if (open === 'add')
    return (
      <>
        {problem}
        <SettingDrill title={text.commands.composer} back={text.back} onBack={close} headingLevel={HEADING.part}>
          <CommandComposer rules={rules} onAdd={addCommand} onCancel={close} />
        </SettingDrill>
      </>
    )
  if (open !== null)
    return (
      <>
        {problem}
        <SettingDrill
          title={text.sandbox[open].name}
          back={text.back}
          aside={countOf(open, rules.sandbox[open])}
          onBack={close}
          headingLevel={HEADING.part}
        >
          <div className={s.drilled}>
            <SandboxList
              list={open}
              values={rules.sandbox[open]}
              onAdd={(value) => sandboxChange(open, value, 'add')}
              onRemove={(value) => sandboxChange(open, value, 'remove')}
            />
          </div>
        </SettingDrill>
      </>
    )

  const project = model.project ?? 'this project'
  const sum = (key: 'asked' | 'allowed' | 'refused' | 'workedAround') => rules.tally.reduce((n, one) => n + one[key], 0)
  const most = rules.tally.toSorted((a, b) => b.refused - a.refused)[0]
  // Sites go in only while the rules let the rest through: with everything allowed, or allowed as the rest.
  const hostsHeld = !rules.allowEverything && rules.permissions !== 'rules'
  // A key for each command by its words, so changing its decision keeps its row (and the focus on its select).
  const seen = new Map<string, number>()
  const keyOf = (rule: CommandRule) => {
    const words = `${rule.match ?? 'prefix'}:${rule.pattern}`
    const times = seen.get(words) ?? 0
    seen.set(words, times + 1)
    return times === 0 ? words : `${words}#${times}`
  }
  return (
    <>
      {problem}
      <SettingGroup title={text.mayTitle} headingLevel={HEADING.part}>
        <SettingList>
          <SettingSwitch
            title={text.reachWeb.title}
            note={text.reachWeb.line}
            more={text.reachWeb.more}
            checked={rules.leadsReachWeb}
            onChange={(leadsReachWeb) => model.change({ leadsReachWeb })}
          />
          <SettingSwitch
            title={text.allowAll.title}
            more={text.allowAll.more(project)}
            {...(rules.allowEverything ? { note: text.allowAll.line } : {})}
            checked={rules.allowEverything}
            onChange={(allowEverything) => model.change({ allowEverything })}
          />
        </SettingList>
      </SettingGroup>
      <SettingGroup title={rules.allowEverything ? text.asksTitle : text.wantsTitle} note={text.checked} headingLevel={HEADING.part}>
        <SettingList>
          {rules.allowEverything
            ? (['history', 'publish', 'speak'] as const).map((kind) => (
                <SettingRow key={kind} title={text.asks[kind].name} more={text.asks[kind].more}>
                  {() => (
                    <Select<AskPlace>
                      label={text.asks[kind].name}
                      variant="quiet"
                      value={askPlaceOf(rules, kind)}
                      options={[
                        { value: 'asks', label: text.place.ask },
                        { value: 'never', label: text.place.never },
                      ]}
                      onChange={(place) => model.change((now) => listsWithAsk(now, kind, place))}
                      width={SELECT}
                    />
                  )}
                </SettingRow>
              ))
            : KINDS.map((kind) => {
                const words = t.kinds[kind]
                return (
                  <SettingRow
                    key={kind}
                    title={text.kinds[kind]}
                    more={`${t.catches} ${words.catches.join(', ')}${words.except === undefined ? '' : `; ${words.except}`}.`}
                  >
                    {() => (
                      <Select<RulePlace>
                        label={text.kinds[kind]}
                        variant="quiet"
                        value={pickedOf(rules, kind)}
                        options={placesFor(rules)}
                        onChange={(place) => model.change((now) => listsWith(now, kind, place))}
                        width={SELECT}
                      />
                    )}
                  </SettingRow>
                )
              })}
          {!rules.allowEverything && (
            <SettingRow title={text.rest.name} more={t.rest.mode[POLICY[rules.permissions]].after}>
              {() => (
                <Select<Mode>
                  label={text.rest.name}
                  variant="quiet"
                  value={rules.permissions}
                  options={MODES.map((mode) => ({ value: mode, label: text.rest.mode[POLICY[mode]] }))}
                  onChange={(permissions) => model.change({ permissions })}
                  width={SELECT}
                />
              )}
            </SettingRow>
          )}
        </SettingList>
      </SettingGroup>
      <SettingGroup
        title={text.commands.title}
        note={text.commands.more}
        headingLevel={HEADING.part}
        action={
          <Button
            ref={(button) => {
              openers.current.add = button
            }}
            variant="quiet"
            size="small"
            icon="plus"
            onClick={() => opening('add')}
          >
            {text.commands.add}
          </Button>
        }
      >
        {rules.commands.length === 0 ? (
          <SettingList>
            <p className={s.none}>{text.commands.none}</p>
          </SettingList>
        ) : (
          <SettingItems label={text.commands.title}>
            {inOrder(rules.commands).map((rule) => {
              const id = commandId(rule)
              return (
                <SettingItem
                  key={keyOf(rule)}
                  icon="terminal"
                  name={<code className={s.pattern}>{rule.pattern}</code>}
                  {...(isExact(rule) ? { detail: text.commands.exact } : {})}
                  fresh={id === fresh}
                  actions={
                    <IconButton
                      icon="close"
                      size="small"
                      label={text.commands.remove(rule.pattern)}
                      onClick={() => model.change((now) => ({ commands: now.commands.filter((each) => commandId(each) !== id) }))}
                    />
                  }
                  control={
                    <Select<CommandRule['decision']>
                      label={rule.pattern}
                      variant="quiet"
                      value={rule.decision}
                      options={DECISIONS}
                      onChange={(decision) => model.change((now) => ({ commands: withDecision(now, id, decision) }))}
                      width={SELECT}
                    />
                  }
                />
              )
            })}
          </SettingItems>
        )}
      </SettingGroup>
      <SettingGroup title={text.sandbox.title} note={text.sandbox.more} headingLevel={HEADING.part}>
        <SettingList>
          {(['commands', 'hosts'] as const).map((list) => {
            const count = countOf(list, rules.sandbox[list])
            return (
              <SettingRow
                key={list}
                title={text.sandbox[list].name}
                more={text.sandbox[list].more}
                note={list === 'hosts' && hostsHeld ? text.sandbox.held(count) : count}
              >
                {(ids) => (
                  <Button
                    ref={(button) => {
                      openers.current[list] = button
                    }}
                    variant="quiet"
                    size="small"
                    aria-label={`${text.sandbox.show} ${text.sandbox[list].name.toLowerCase()}`}
                    {...(ids.describedBy === undefined ? {} : { 'aria-describedby': ids.describedBy })}
                    onClick={() => opening(list)}
                  >
                    {text.sandbox.show}
                  </Button>
                )}
              </SettingRow>
            )
          })}
        </SettingList>
      </SettingGroup>
      <SettingGroup title={text.tally.title} note={tallyWords(rules.tally)} headingLevel={HEADING.part}>
        <SettingList>
          <div className={s.figures}>
            {rules.tally.length === 0 ? (
              <span className={s.none}>{t.tally.none}</span>
            ) : (
              <SettingFigures
                items={[
                  { figure: sum('asked'), name: text.tally.asked(sum('allowed')) },
                  { figure: sum('refused'), name: text.tally.refused(sum('workedAround')) },
                ]}
                {...(most !== undefined && most.refused > 0 ? { foot: text.tally.most(kindName(most.kind), most.refused) } : {})}
              />
            )}
          </div>
        </SettingList>
      </SettingGroup>
    </>
  )
}

/* ---- the Tasks' sentences --------------------------------------------------------------------------------------- */

const limitOf = (usageLimit: ProjectRulesView['usageLimit']): LimitPolicy => {
  switch (usageLimit) {
    case 'move':
      return LimitPolicy.Move
    case 'wait':
      return LimitPolicy.Wait
    case 'ask':
      return LimitPolicy.Ask
  }
}
const usageLimitOf = (limit: LimitPolicy): ProjectRulesView['usageLimit'] => {
  switch (limit) {
    case LimitPolicy.Move:
      return 'move'
    case LimitPolicy.Wait:
      return 'wait'
    case LimitPolicy.Ask:
      return 'ask'
    default:
      return unreachable(limit)
  }
}

/** How a task ends: a draft where the project hasn't said, as the runtime does where the host is connected. */
export const endOf = (end: ProjectRulesView['end']): TaskEnd => {
  switch (end) {
    case null:
    case 'draft':
      return TaskEnd.DraftPr
    case 'ready':
      return TaskEnd.ReadyPr
    case 'none':
      return TaskEnd.PushOnly
    case 'here':
      return TaskEnd.KeepHere
  }
}
const endsAs = (end: TaskEnd): NonNullable<ProjectRulesView['end']> => {
  switch (end) {
    case TaskEnd.DraftPr:
      return 'draft'
    case TaskEnd.ReadyPr:
      return 'ready'
    case TaskEnd.PushOnly:
      return 'none'
    case TaskEnd.KeepHere:
      return 'here'
    default:
      return unreachable(end)
  }
}

/** Althar's own patterns, where a repository's docs say nothing and the person set none. */
export const OWN = { branch: 'althar/{key}-{slug}', title: '{title}' } as const

/** What each repository's docs say of a kind of name. */
const namingOf = (rules: ProjectRulesView, kind: 'branch' | 'title') =>
  rules.conventions.map((repository) => ({
    id: repository.repository,
    name: repository.repository,
    found: repository[kind],
  }))

/** The agents with more than one account, as the accounts are said. */
export const agentAccountsOf = (agents: ReadonlyArray<AgentStatus>) =>
  agents
    .filter((agent) => agent.accounts.length > 1)
    .map((agent) => ({
      id: agent.id,
      name: agent.name,
      accounts: agent.accounts.map((account) => ({
        id: account.id,
        label: account.name,
      })),
    }))

/**
 * What a project's task does when it is finished and when an agent's usage runs out, as its rules say it: the Finished and
 * Limits sentences, which sit in its Tasks.
 */
export function TaskRules({
  model,
  headingLevel,
  show,
}: {
  model: RulesModel
  headingLevel: ComponentProps<typeof ProjectTaskRules>['headingLevel']
  show?: ComponentProps<typeof ProjectTaskRules>['show']
}) {
  const { rules } = model
  const example = text.example(model.project ?? '')
  if (rules === null) return null
  return (
    <ProjectTaskRules
      headingLevel={headingLevel}
      {...(show === undefined ? {} : { show })}
      end={endOf(rules.end)}
      onEndChange={(end) => model.change({ end: endsAs(end) })}
      branches={{
        value: rules.branchPattern,
        onChange: (pattern) => model.setPattern('branch', pattern),
        error: model.patternErrors.branch,
        exampleOf: (pattern) => fillPattern(pattern, example),
        fallback: OWN.branch,
        repositories: namingOf(rules, 'branch'),
      }}
      titles={{
        value: rules.titlePattern,
        onChange: (pattern) => model.setPattern('title', pattern),
        error: model.patternErrors.title,
        exampleOf: (pattern) => fillPattern(pattern, example),
        fallback: OWN.title,
        repositories: namingOf(rules, 'title'),
      }}
      templates={rules.conventions.map((repository) => ({
        id: repository.repository,
        name: repository.repository,
        path: repository.template,
      }))}
      limit={limitOf(rules.usageLimit)}
      onLimitChange={(limit) => model.change({ usageLimit: usageLimitOf(limit) })}
      agentAccounts={agentAccountsOf(model.agents)}
      rotate={rules.rotateAccounts}
      onRotateChange={(rotateAccounts) => model.change({ rotateAccounts })}
      accountStrategy={rules.accountStrategy}
      onAccountStrategyChange={(accountStrategy) => model.change({ accountStrategy, rotateAccounts: rotatesAccounts(accountStrategy) })}
      allowed={rules.onlyAccounts ?? {}}
      onAllowedChange={(agentId, ids) => {
        const every = model.agents.find((agent) => agent.id === agentId)?.accounts.length ?? 0
        model.change((now) => {
          const { [agentId]: _, ...others } = now.onlyAccounts ?? {}
          const only = ids.length === every ? others : { ...others, [agentId]: ids }
          return {
            onlyAccounts: Object.keys(only).length === 0 ? null : only,
          }
        })
      }}
    />
  )
}
