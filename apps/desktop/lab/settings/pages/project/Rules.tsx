import { useState } from 'react'

import { type CommandRule, commandStartOf, hostOf, type ProjectRulesView } from '@althar/contracts'
import { CommandMatch, Icon, PermissionPolicy, RuleKind, RulePlace } from '@althar/ui/foundations'
import { Field, IconButton, Problem, Select, Switch } from '@althar/ui/primitives'
import { projectRulesText } from '@althar/ui/screens'

import { askPlaceOf, listsWith, listsWithAsk, sandboxEdited, withCommand } from '../../../../src/renderer/features/rules/RulesSection'
import { useLook } from '../../state'
import { Drill } from '../../system/Drill'
import { Figures, Item, List, Quiet, Row, Rows, Section } from '../../system/Page'
import type { BodyProps } from './ProjectBody'
import r from './rules.module.css'

/*
 * Rules: what a project's agents do on their own. Every rule is a row with the same control, never a sentence: what
 * an agent wants to do, on the left; Ask me, Go ahead or Never, on the right. Commands with a rule of their own are a
 * list under them. The sandbox is named for what it means (what runs with full access, the sites reached without
 * asking), each a count that opens to its list. The last 14 days are a line of figures at the foot.
 */

const t = projectRulesText

/** What an agent may want to do, in the order the rows say them, named as a person would. */
const KINDS: ReadonlyArray<{ readonly kind: RuleKind; readonly name: string }> = [
  { kind: RuleKind.DefaultBranch, name: 'Push to the default branch' },
  { kind: RuleKind.ForcePush, name: 'Force push' },
  { kind: RuleKind.ManyBranches, name: 'Push every branch, tags, or a pattern' },
  { kind: RuleKind.DeleteBranch, name: 'Delete other branches' },
  { kind: RuleKind.Deploy, name: 'Deploy or publish' },
  { kind: RuleKind.Outside, name: 'Write outside the task’s folder' },
  { kind: RuleKind.Speak, name: 'Post for you' },
]

/** While everything is allowed, what still asks: what can't be undone, in three kinds. */
const ASKS = [
  {
    kind: 'history' as const,
    name: 'Rewrite or remove git history',
    tip: 'Pushing to the default branch, force pushes, pushing many branches or tags, and deleting other branches.',
  },
  { kind: 'publish' as const, name: 'Deploy or publish', tip: `Catches ${t.kinds[RuleKind.Deploy].catches.join(', ')}.` },
  { kind: 'speak' as const, name: 'Post for you', tip: `Catches ${t.kinds[RuleKind.Speak].catches.join(', ')}.` },
]

const placeOf = (rules: ProjectRulesView, kind: RuleKind): RulePlace =>
  rules.never.includes(kind)
    ? RulePlace.Never
    : rules.alwaysAsk.includes(kind)
      ? RulePlace.Ask
      : rules.alwaysAllow.includes(kind)
        ? RulePlace.Allow
        : RulePlace.Rest

const PLACES = [
  { value: RulePlace.Ask, label: 'Ask me' },
  { value: RulePlace.Rest, label: 'Go ahead' },
  { value: RulePlace.Never, label: 'Never' },
]

const MODES = [PermissionPolicy.Rules, PermissionPolicy.Coordinator, PermissionPolicy.Ask] as const
const modeOf = { rules: PermissionPolicy.Rules, coordinator: PermissionPolicy.Coordinator, ask: PermissionPolicy.Ask } as const
const permissionsOf = {
  [PermissionPolicy.Rules]: 'rules',
  [PermissionPolicy.Coordinator]: 'coordinator',
  [PermissionPolicy.Ask]: 'ask',
} as const

/** One width for every rule's select, so their values stand in one column. */
const SELECT = 168
const MODE_LABEL = {
  [PermissionPolicy.Rules]: 'Go ahead',
  [PermissionPolicy.Coordinator]: 'Coordinator decides',
  [PermissionPolicy.Ask]: 'Ask me',
} as const

const DECISIONS: ReadonlyArray<{ value: CommandRule['decision']; label: string }> = [
  { value: 'ask', label: 'Ask me' },
  { value: 'allow', label: 'Go ahead' },
  { value: 'never', label: 'Never' },
]

/* ---- the sandbox's lists, grouped by what they're for ------------------------------------------------------------- */

const COMMAND_GROUPS: ReadonlyArray<readonly [string, RegExp]> = [
  ['Tests', /test|vitest|jest|playwright|e2e|bench/],
  ['Mobile', /xcrun|xcode|pod |pod$|expo|emulator|gradle|codesign|simctl|security/],
  [
    'Servers and builds',
    /dev\b|start|serve|wrangler|vite|webpack|storybook|relay|docker|electron|althar(-host)?\.js|next|nuxt|astro|cargo/,
  ],
  ['Git', /^git /],
]
const commandGroups = (commands: ReadonlyArray<string>) => {
  const groups = new Map<string, string[]>()
  for (const one of commands) {
    const name = COMMAND_GROUPS.find(([, test]) => test.test(one))?.[0] ?? 'Shell'
    groups.set(name, [...(groups.get(name) ?? []), one])
  }
  return [...COMMAND_GROUPS.map(([name]) => name), 'Shell'].flatMap((name) =>
    groups.has(name) ? [{ name, items: groups.get(name) ?? [] }] : [],
  )
}
const SITES: Record<string, string> = {
  github: 'GitHub',
  githubusercontent: 'GitHub',
  npmjs: 'npm',
  crates: 'Rust crates',
  playwright: 'Playwright',
  microsoft: 'Playwright',
  azureedge: 'Playwright',
  nodejs: 'Node',
  linear: 'Linear',
  clickup: 'ClickUp',
  trello: 'Trello',
}
const hostGroups = (hosts: ReadonlyArray<string>) => {
  const groups = new Map<string, string[]>()
  for (const one of hosts) {
    const parts = one.split('.')
    const name = SITES[parts.at(-2) ?? ''] ?? parts.slice(-2).join('.')
    groups.set(name, [...(groups.get(name) ?? []), one])
  }
  return [...groups].map(([name, items]) => ({ name, items }))
}

/** A sandbox list, opened: its entries by what they're for, each taken out on hover, and one added by typing. */
function Tokens({
  groups,
  onRemove,
  onAdd,
  add,
}: {
  groups: ReadonlyArray<{ name: string; items: ReadonlyArray<string> }>
  onRemove: (value: string) => void
  onAdd: (typed: string) => string | undefined
  add: string
}) {
  const [typed, setTyped] = useState('')
  const [problem, setProblem] = useState<string | null>(null)
  return (
    <div className={r.tokens}>
      {groups.map((group) => (
        <div key={group.name} className={r.group}>
          <span className={r.groupName}>
            {group.name} <span className={r.count}>{group.items.length}</span>
          </span>
          <span className={r.list}>
            {group.items.map((one) => (
              <span key={one} className={r.token}>
                <code>{one}</code>
                <button type="button" className={r.remove} aria-label={`Take out ${one}`} onClick={() => onRemove(one)}>
                  <Icon name="close" size={9} />
                </button>
              </span>
            ))}
          </span>
        </div>
      ))}
      <form
        className={r.add}
        onSubmit={(event) => {
          event.preventDefault()
          const said = onAdd(typed)
          setProblem(said ?? null)
          if (said === undefined) setTyped('')
        }}
      >
        <Field value={typed} onChange={(event) => setTyped(event.target.value)} placeholder={add} aria-label={add} className={r.addField} />
        {problem !== null && (
          <Problem as="span" size="small">
            {problem}
          </Problem>
        )}
      </form>
    </div>
  )
}

/* ---- the page ----------------------------------------------------------------------------------------------------- */

export function Rules({ rules: model }: BodyProps) {
  const look = useLook()
  const rules = model.rules
  const [open, setOpen] = useState<'commands' | 'hosts' | null>(null)
  const [adding, setAdding] = useState<string | null>(null)
  const [addProblem, setAddProblem] = useState<string | null>(null)
  if (rules === null) return null
  const project = model.project ?? 'this project'
  const sandboxAdd = (list: 'commands' | 'hosts', typed: string): string | undefined => {
    const value = list === 'hosts' ? hostOf(typed) : commandStartOf(typed)
    if (value === null) return list === 'hosts' ? t.sandbox.empty.hosts : t.sandbox.empty.commands
    if (rules.sandbox[list].includes(value)) return undefined
    model.change((now) => ({ sandbox: { [list]: sandboxEdited(now.sandbox.edits[list], value, 'add') } }))
    return undefined
  }
  const sandboxRemove = (list: 'commands' | 'hosts', value: string) =>
    model.change((now) => ({ sandbox: { [list]: sandboxEdited(now.sandbox.edits[list], value, 'remove') } }))
  const removeCommand = (rule: CommandRule) =>
    model.change((now) => ({ commands: now.commands.filter((one) => !(one.pattern === rule.pattern && one.decision === rule.decision)) }))
  const tally = rules.tally
  const sum = (key: 'asked' | 'allowed' | 'refused' | 'workedAround') => tally.reduce((n, one) => n + one[key], 0)
  const most = [...tally].sort((a, b) => b.refused - a.refused)[0]
  // B · a sandbox list opened in place, as a computer opens in Computers.
  if (look === 'b' && open !== null)
    return (
      <Drill
        title={open === 'commands' ? 'Full access' : 'Sites without asking'}
        back="Rules"
        aside={open === 'commands' ? `${rules.sandbox.commands.length} commands` : `${rules.sandbox.hosts.length} sites`}
        onBack={() => setOpen(null)}
      >
        <div className={r.drilled}>
          <Tokens
            groups={open === 'commands' ? commandGroups(rules.sandbox.commands) : hostGroups(rules.sandbox.hosts)}
            onRemove={(value) => sandboxRemove(open, value)}
            onAdd={(typed) => sandboxAdd(open, typed)}
            add={open === 'commands' ? 'Add a command, as it starts' : 'Add a site, such as registry.npmjs.org'}
          />
        </div>
      </Drill>
    )
  const kindName = (kind: string) =>
    (t.kinds as Record<string, { name: string } | undefined>)[kind]?.name ?? (t.tally.names as Record<string, string>)[kind] ?? kind
  return (
    <>
      {model.error !== null && <Problem>{model.error}</Problem>}
      <Section title="Agents may">
        <Rows>
          <Row
            name="Reach the web"
            tip={`Search and read websites without asking. Pages could steer a lead into sending private code in a URL. Outside pull request reviews stay offline. From new sessions on.`}
            control={
              <Switch checked={rules.leadsReachWeb} onChange={(leadsReachWeb) => model.change({ leadsReachWeb })} label="Reach the web" />
            }
          />
          <Row
            name="Do anything without asking"
            tip={`${t.allowAll.note(project)} Your commands’ own rules hold too.`}
            line={rules.allowEverything ? 'Only what can’t be undone asks' : undefined}
            control={
              <Switch
                checked={rules.allowEverything}
                onChange={(allowEverything) => model.change({ allowEverything })}
                label="Do anything without asking"
              />
            }
          />
        </Rows>
      </Section>
      <Section
        title={rules.allowEverything ? 'What still asks' : 'An agent wants to'}
        tip="Each is checked as an agent asks, in every task of this project, from its next request on. No agent, in any project, reads your credentials or keys, or reaches the code host except through Althar."
      >
        <Rows>
          {rules.allowEverything
            ? ASKS.map((one) => (
                <Row
                  key={one.kind}
                  name={one.name}
                  tip={one.tip}
                  control={
                    <Select<'asks' | 'never'>
                      label={one.name}
                      variant="quiet"
                      value={askPlaceOf(rules, one.kind)}
                      options={[
                        { value: 'asks', label: 'Ask me' },
                        { value: 'never', label: 'Never' },
                      ]}
                      onChange={(place) => model.change((now) => listsWithAsk(now, one.kind, place))}
                      width={SELECT}
                    />
                  }
                />
              ))
            : KINDS.map((one) => (
                <Row
                  key={one.kind}
                  name={one.name}
                  tip={`Catches ${t.kinds[one.kind].catches.join(', ')}${'except' in t.kinds[one.kind] ? `; ${(t.kinds[one.kind] as { except: string }).except}` : ''}.`}
                  control={
                    <Select<RulePlace>
                      label={one.name}
                      variant="quiet"
                      value={placeOf(rules, one.kind) === RulePlace.Allow ? RulePlace.Rest : placeOf(rules, one.kind)}
                      options={PLACES}
                      onChange={(place) =>
                        model.change((now) => listsWith(now, one.kind, place === RulePlace.Rest ? RulePlace.Allow : place))
                      }
                      width={SELECT}
                    />
                  }
                />
              ))}
          {!rules.allowEverything && (
            <Row
              name="Anything else"
              tip={t.rest.mode[modeOf[rules.permissions]].after}
              control={
                <Select<(typeof MODES)[number]>
                  label="Anything else"
                  variant="quiet"
                  value={modeOf[rules.permissions]}
                  options={MODES.map((one) => ({ value: one, label: MODE_LABEL[one] }))}
                  onChange={(mode) => model.change({ permissions: permissionsOf[mode] })}
                  width={SELECT}
                />
              }
            />
          )}
        </Rows>
      </Section>
      <Section
        title="Commands"
        tip="A command with a rule of its own, matched by how it starts (or the whole line, where it says so). Never and Ask me come before Go ahead."
        action={
          <Quiet icon="plus" onClick={() => setAdding(adding === null ? '' : null)}>
            Add a command
          </Quiet>
        }
      >
        <List>
          {rules.commands.map((one) => (
            <Item
              key={`${one.decision}:${one.pattern}`}
              icon="terminal"
              name={<code className={r.pattern}>{one.pattern}</code>}
              {...(one.match === 'exact' ? { detail: 'The whole line' } : {})}
              actions={<IconButton icon="close" size="small" label={`Take out ${one.pattern}`} onClick={() => removeCommand(one)} />}
              control={
                <Select<CommandRule['decision']>
                  label={one.pattern}
                  variant="quiet"
                  value={one.decision}
                  options={DECISIONS}
                  onChange={(decision) =>
                    model.change((now) => ({
                      commands: now.commands.map((rule) =>
                        rule.pattern === one.pattern && rule.match === one.match ? { ...rule, decision } : rule,
                      ),
                    }))
                  }
                  width={SELECT}
                />
              }
            />
          ))}
          {adding !== null && (
            <form
              className={r.newCommand}
              onSubmit={(event) => {
                event.preventDefault()
                const added = withCommand(rules, RulePlace.Ask, adding, CommandMatch.Prefix)
                if (added !== null && 'problem' in added) return setAddProblem(added.problem)
                if (added !== null) model.change({ commands: added.commands })
                setAdding(null)
                setAddProblem(null)
              }}
            >
              <Field
                autoFocus
                value={adding}
                onChange={(event) => setAdding(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Escape') setAdding(null)
                }}
                placeholder="How the command starts; it asks you first"
                aria-label="A command"
                className={r.addField}
              />
              {addProblem !== null && (
                <Problem as="span" size="small">
                  {addProblem}
                </Problem>
              )}
            </form>
          )}
        </List>
      </Section>
      <Section
        title="Outside the sandbox"
        tip="Agents work in a sandbox: it keeps them to the task’s folder, and asks before anything leaves it. What’s here goes past it from the start, without asking; everything else meets the rules above."
      >
        <Rows>
          <Row
            name="Full access"
            tip="These commands run outside the sandbox, as if you ran them: with all of this Mac and the network. However they’re started, npx vite as vite."
            line={`${rules.sandbox.commands.length} commands`}
            control={
              <Quiet onClick={() => setOpen(open === 'commands' ? null : 'commands')}>{open === 'commands' ? 'Hide' : 'Show'}</Quiet>
            }
            {...(open === 'commands' && look !== 'b'
              ? {
                  under: (
                    <Tokens
                      groups={commandGroups(rules.sandbox.commands)}
                      onRemove={(value) => sandboxRemove('commands', value)}
                      onAdd={(typed) => sandboxAdd('commands', typed)}
                      add="Add a command, as it starts"
                    />
                  ),
                }
              : {})}
          />
          <Row
            name="Sites without asking"
            tip="Agents reach these from the sandbox without asking. Any other site asks first."
            line={`${rules.sandbox.hosts.length} sites`}
            control={<Quiet onClick={() => setOpen(open === 'hosts' ? null : 'hosts')}>{open === 'hosts' ? 'Hide' : 'Show'}</Quiet>}
            {...(open === 'hosts' && look !== 'b'
              ? {
                  under: (
                    <Tokens
                      groups={hostGroups(rules.sandbox.hosts)}
                      onRemove={(value) => sandboxRemove('hosts', value)}
                      onAdd={(typed) => sandboxAdd('hosts', typed)}
                      add="Add a site, such as registry.npmjs.org"
                    />
                  ),
                }
              : {})}
          />
        </Rows>
      </Section>
      <Section
        title="Last 14 days"
        tip={
          tally.length === 0
            ? t.tally.none
            : tally.map((one) => `${kindName(one.kind)}: asked ${one.asked}, refused ${one.refused}.`).join(' ')
        }
      >
        <Rows>
          <div className={r.figures}>
            {tally.length === 0 ? (
              <span className={r.none}>Nothing asked you or was refused.</span>
            ) : (
              <Figures
                items={[
                  { figure: sum('asked'), name: `asked you, ${sum('allowed')} allowed` },
                  { figure: sum('refused'), name: `refused, ${sum('workedAround')} done another way` },
                ]}
                {...(most !== undefined && most.refused > 0
                  ? { foot: `Most refused: ${kindName(most.kind).toLowerCase()}, ${most.refused} times.` }
                  : {})}
              />
            )}
          </div>
        </Rows>
      </Section>
    </>
  )
}
