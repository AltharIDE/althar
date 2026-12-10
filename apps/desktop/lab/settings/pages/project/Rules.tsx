import { useState } from 'react'

import type { CommandRule, ProjectRulesView } from '@althar/contracts'
import { PermissionPolicy, RuleKind, RulePlace } from '@althar/ui/foundations'
import { IconButton, Problem, Select, Switch } from '@althar/ui/primitives'
import { projectRulesText } from '@althar/ui/screens'

import { askPlaceOf, listsWith, listsWithAsk, sandboxEdited } from '../../../../src/renderer/features/rules/RulesSection'
import { useLook } from '../../state'
import { Drill } from '../../system/Drill'
import { Figures, Item, List, Quiet, Row, Rows, Section } from '../../system/Page'
import { CommandComposer } from './CommandComposer'
import type { BodyProps } from './ProjectBody'
import { countOf, SandboxList } from './SandboxList'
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

/** Commands in the order they're checked: Never, then Ask me, then Go ahead; each by its words. */
const RANK: Record<CommandRule['decision'], number> = { never: 0, ask: 1, allow: 2 }
const inOrder = (commands: ProjectRulesView['commands']) =>
  commands.toSorted((a, b) => RANK[a.decision] - RANK[b.decision] || a.pattern.localeCompare(b.pattern))

/* ---- the page ----------------------------------------------------------------------------------------------------- */

export function Rules({ rules: model }: BodyProps) {
  const look = useLook()
  const rules = model.rules
  // A sandbox list opened, or (in B) a command being added, over the page.
  const [open, setOpen] = useState<'commands' | 'hosts' | 'add' | null>(null)
  // A and C: a command being added, under the list.
  const [adding, setAdding] = useState(false)
  // The command just added, lit where it landed.
  const [fresh, setFresh] = useState<string | null>(null)
  if (rules === null) return null
  const project = model.project ?? 'this project'
  const sandboxAdd = (list: 'commands' | 'hosts', value: string) =>
    model.change((now) => ({ sandbox: { [list]: sandboxEdited(now.sandbox.edits[list], value, 'add') } }))
  const commandAdded = (commands: ReadonlyArray<CommandRule>, pattern: string) => {
    model.change({ commands })
    setFresh(pattern)
    setAdding(false)
    setOpen(null)
  }
  const sandboxRemove = (list: 'commands' | 'hosts', value: string) =>
    model.change((now) => ({ sandbox: { [list]: sandboxEdited(now.sandbox.edits[list], value, 'remove') } }))
  const removeCommand = (rule: CommandRule) =>
    model.change((now) => ({ commands: now.commands.filter((one) => !(one.pattern === rule.pattern && one.decision === rule.decision)) }))
  const tally = rules.tally
  const sum = (key: 'asked' | 'allowed' | 'refused' | 'workedAround') => tally.reduce((n, one) => n + one[key], 0)
  const most = [...tally].sort((a, b) => b.refused - a.refused)[0]
  // B · a command being added, over the page, with a way back.
  if (look === 'b' && open === 'add')
    return (
      <Drill title="New command" back="Rules" onBack={() => setOpen(null)}>
        <CommandComposer rules={rules} onAdd={commandAdded} onCancel={() => setOpen(null)} />
      </Drill>
    )
  // B · a sandbox list opened in place, as a computer opens in Computers.
  if (look === 'b' && (open === 'commands' || open === 'hosts'))
    return (
      <Drill
        title={open === 'commands' ? 'Full access' : 'Sites without asking'}
        back="Rules"
        aside={countOf(open, rules.sandbox[open])}
        onBack={() => setOpen(null)}
      >
        <div className={r.drilled}>
          <SandboxList
            list={open}
            values={rules.sandbox[open]}
            onAdd={(value) => sandboxAdd(open, value)}
            onRemove={(value) => sandboxRemove(open, value)}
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
          <Quiet icon="plus" onClick={() => (look === 'b' ? setOpen('add') : setAdding(!adding))}>
            Add a command
          </Quiet>
        }
      >
        <List>
          {inOrder(rules.commands).map((one) => (
            <Item
              key={`${one.decision}:${one.pattern}`}
              icon="terminal"
              name={<code className={r.pattern}>{one.pattern}</code>}
              {...(one.match === 'exact' ? { detail: 'The whole line' } : {})}
              fresh={one.pattern === fresh}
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
        </List>
        {adding && look !== 'b' && <CommandComposer rules={rules} onAdd={commandAdded} onCancel={() => setAdding(false)} />}
      </Section>
      <Section
        title="Outside the sandbox"
        tip="Agents work in a sandbox: it keeps them to the task’s folder, and asks before anything leaves it. What’s here goes past it from the start, without asking; everything else meets the rules above."
      >
        <Rows>
          <Row
            name="Full access"
            tip="These commands run outside the sandbox, as if you ran them: with all of this Mac and the network. However they’re started, npx vite as vite."
            line={countOf('commands', rules.sandbox.commands)}
            control={
              <Quiet onClick={() => setOpen(open === 'commands' ? null : 'commands')}>{open === 'commands' ? 'Hide' : 'Show'}</Quiet>
            }
            {...(open === 'commands' && look !== 'b'
              ? {
                  under: (
                    <SandboxList
                      list="commands"
                      values={rules.sandbox.commands}
                      onAdd={(value) => sandboxAdd('commands', value)}
                      onRemove={(value) => sandboxRemove('commands', value)}
                    />
                  ),
                }
              : {})}
          />
          <Row
            name="Sites without asking"
            tip="Agents reach these from the sandbox without asking. Any other site asks first."
            line={countOf('hosts', rules.sandbox.hosts)}
            control={<Quiet onClick={() => setOpen(open === 'hosts' ? null : 'hosts')}>{open === 'hosts' ? 'Hide' : 'Show'}</Quiet>}
            {...(open === 'hosts' && look !== 'b'
              ? {
                  under: (
                    <SandboxList
                      list="hosts"
                      values={rules.sandbox.hosts}
                      onAdd={(value) => sandboxAdd('hosts', value)}
                      onRemove={(value) => sandboxRemove('hosts', value)}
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
