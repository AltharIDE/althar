import type { ProjectRepository, Runnable, WorksIn } from '@althar/contracts'
import { Icon, ProjectInk, ProjectMark } from '@althar/ui/foundations'
import { BranchSelect, Button, Field, IconButton, LinkButton, Segmented, Select, Switch, Tooltip } from '@althar/ui/primitives'
import { projectRulesText } from '@althar/ui/screens'
import { newProjectDefaultsText, projectIdentityText, RepositorySetups, repositoryFilesWords } from '@althar/ui/setup'
import { type ComponentType, type ReactNode, useState } from 'react'

import { TaskRules } from '../../../../src/renderer/features/rules/RulesSection'
import type { RulesModel } from '../../../../src/renderer/features/rules/useRules'
import type { ProjectSettingsModel } from '../../../../src/renderer/features/projectSettings/useProjectSettings'
import { useSetups } from '../../../../src/renderer/features/projectSettings/useSetups'
import { listedOf, RunDialogs, useRunDialogs } from '../../../../src/renderer/features/runs/Runs'
import { useWorkToward } from '../../../../src/renderer/shared/repositories/useWorkToward'
import { shortFolder } from '../../../../src/renderer/shared/words/folders'
import { usePick } from '../../state.ts'
import { Parts } from './Parts'
import { Info, More, Row, RowActions, Rows, Section, Summary, Table, Tally, Tokens, useGrouped, Well } from './system'
import p from './pages.module.css'

/*
 * The project's settings, each page made of the system's parts. General, Tasks and Running are drawn again here; Code
 * and issues, Rules, Instructions and Notes are today's pages, whose kit parts (SettingGroup, SettingRow, SettingSwitch,
 * the rules' sentences) the system draws, with Rules' sandbox and tally in its own parts. The quick cards are gone from
 * the side: what they said is on the pages, said once.
 */

type Section = 'general' | 'code' | 'tasks' | 'rules' | 'running' | 'instructions' | 'notes'

/** Each page's lede: what it governs, in a line. */
export const LEDES: Record<Section, (project: string) => string> = {
  general: (project) => `What ${project} is called, how its mark looks, and where it lives.`,
  code: (project) => `The repositories that make ${project}, where their work goes, and where its issues are.`,
  tasks: (project) => `How ${project}’s tasks start, go and finish.`,
  rules: (project) => `What ${project}’s agents do on their own, and what they ask you first.`,
  running: () => 'What Run starts, and how each task’s copy is set up and taken down.',
  instructions: () => 'What every agent here reads before it starts, beside your instructions for every project.',
  notes: () => 'Decisions the coordinator keeps, so each of its sessions starts knowing them.',
}

/** Althar's own pages' ledes, under the system. */
const ALTHAR_LEDES: Record<string, string> = {
  account: 'Who you are to Althar, and what it keeps for you.',
  agents: 'The agents Althar runs, how each signs in, and the models it may use.',
  'mcp-servers': 'The tools every agent here can reach, beyond its own.',
  skills: 'What your agents know how to do, and where each skill comes from.',
  instructions: 'What every agent reads before it starts, in every project.',
  'code-hosts': 'Where your code and issues live, and how Althar signs in there.',
  tasks: 'How every task goes, and what new projects start with.',
  'pull-requests': 'How a task’s pull request is written, and what goes on it.',
  computers: 'The computers your tasks can run on, this one among them.',
  'this-mac': 'How much of this Mac Althar’s work may use, and when it keeps it awake.',
  notifications: 'When Althar tells you something, and how.',
  appearance: 'How Althar looks, and where it shows at the edge of the screen.',
  'editor-and-browser': 'Where a file opens, and how links and pages open.',
  about: 'Which Althar this is, its updates, and what it reports.',
}

/** Althar's own page's lede, under the system. */
export const useAltharLede = (section: string) => {
  const pick = usePick('settings')
  return pick === 'today' || pick === 'b' ? {} : { lede: ALTHAR_LEDES[section] ?? '' }
}

/** The page's title and lede, as the system gives them: Its parts under P. */
export const labHead = (pick: string, section: string, title: string, project: string) =>
  pick === 'today' || pick === 'b'
    ? { title }
    : pick === 'parts'
      ? { title: 'Its parts', lede: 'The settings system, part by part.' }
      : { title, lede: LEDES[section as Section]?.(project) ?? '' }

interface BodyProps {
  readonly section: Section
  readonly projectId: string
  readonly model: ProjectSettingsModel
  readonly rules: RulesModel
  readonly repositories: ReadonlyArray<
    Pick<ProjectRepository, 'id' | 'name' | 'path' | 'host' | 'setup' | 'defaultBranch' | 'workToward' | 'branches'>
  > | null
  readonly runnables: ReadonlyArray<Runnable> | null
  readonly onSection: (section: Section) => void
}

/** What the section open holds: the system's page where one is drawn, else today's on the system's parts. */
export function LabSectionBody({
  pick,
  Today,
  ...props
}: BodyProps & { readonly pick: string; readonly Today: ComponentType<Record<string, unknown>> }) {
  if (pick === 'parts') return <Parts />
  if (pick !== 'today')
    switch (props.section) {
      case 'general':
        return <General {...props} />
      case 'tasks':
        return <Tasks {...props} />
      case 'running':
        return <Running {...props} />
      default:
        break
    }
  return <Today {...(props as unknown as Record<string, unknown>)} />
}

/* ---- General ----------------------------------------------------------------------------------------------------- */

/** Six inks more than the project's twelve, for a palette with more to it: the lab's own, kept here only. */
const NEW_INKS = [
  { id: 'saffron', name: 'Saffron', hex: '#c98f1f' },
  { id: 'lime', name: 'Lime', hex: '#7f9a2b' },
  { id: 'pine', name: 'Pine', hex: '#2f6049' },
  { id: 'cobalt', name: 'Cobalt', hex: '#3657b0' },
  { id: 'iris', name: 'Iris', hex: '#6d5bbf' },
  { id: 'coral', name: 'Coral', hex: '#d2664c' },
] as const

const INKS = Object.values(ProjectInk)

function General({ model, projectId, repositories, onSection }: BodyProps) {
  const [draft, setDraft] = useState<string | null>(null)
  const [own, setOwn] = useState<(typeof NEW_INKS)[number] | null>(null)
  const name = model.name ?? ''
  const ink = (model.ink ?? ProjectInk.Teal) as ProjectInk
  const keep = () => {
    if (draft !== null && draft.trim() !== '' && draft.trim() !== name) model.rename(draft.trim())
    setDraft(null)
  }
  const inkName = own?.name ?? projectIdentityText.inks[ink]
  const style = own === null ? undefined : ({ '--mark-ink': own.hex } as never)
  const names = (repositories ?? []).map((one) => one.name)
  const grouped = useGrouped()
  const shownName = draft ?? name
  return (
    <>
      <Section title="Identity" lede="How it shows on its tab, on the home and on your phone.">
        <div className={p.identity}>
          <div className={p.preview}>
            <ProjectMark seed={projectId} ink={ink} size={88} style={style} />
          </div>
          <div className={p.fields}>
            <label className={p.fieldLabel} htmlFor="lab-name">
              Name
            </label>
            <Field
              id="lab-name"
              size="large"
              value={draft ?? name}
              onChange={(event) => setDraft(event.target.value)}
              onBlur={keep}
              onKeyDown={(event) => {
                if (event.key === 'Enter') keep()
                if (event.key === 'Escape') setDraft(null)
              }}
              className={p.name}
            />
            <span className={p.fieldLabel}>
              Colour <span className={p.inkName}>{inkName}</span>
              {grouped && (
                <Info>
                  Its mark is drawn from the project itself, so it stays as you rename it. A colour another project has says whose on hover.
                </Info>
              )}
            </span>
            <div className={p.palette} role="radiogroup" aria-label="Colour">
              {INKS.map((one) => (
                <Tooltip
                  key={one}
                  label={
                    model.taken[one] === undefined
                      ? projectIdentityText.inks[one]
                      : `${projectIdentityText.inks[one]}, ${model.taken[one]}’s`
                  }
                >
                  <button
                    type="button"
                    role="radio"
                    aria-checked={own === null && one === ink}
                    aria-label={projectIdentityText.inks[one]}
                    className={p.swatch}
                    data-taken={model.taken[one] === undefined ? undefined : ''}
                    onClick={() => {
                      setOwn(null)
                      model.setInk(one)
                    }}
                  >
                    <ProjectMark seed={projectId} ink={one} size={30} />
                  </button>
                </Tooltip>
              ))}
              {NEW_INKS.map((one) => (
                <Tooltip key={one.id} label={`${one.name} · new`}>
                  <button
                    type="button"
                    role="radio"
                    aria-checked={own?.id === one.id}
                    aria-label={one.name}
                    className={p.swatch}
                    data-new=""
                    onClick={() => setOwn(one)}
                  >
                    <ProjectMark seed={projectId} ink={ink} size={30} style={{ '--mark-ink': one.hex } as never} />
                  </button>
                </Tooltip>
              ))}
            </div>
            {!grouped && (
              <span className={p.fieldNote}>
                Its mark is drawn from the project itself, so it stays as you rename it. A colour another project has says whose on hover.
              </span>
            )}
          </div>
        </div>
        {grouped && (
          <div className={p.shows} aria-label="Where it shows">
            <span className={p.showsTab}>
              <ProjectMark seed={projectId} ink={ink} size={18} style={style} />
              {shownName}
            </span>
            <span className={p.showsHome}>
              <ProjectMark seed={projectId} ink={ink} size={28} style={style} />
              <span className={p.showsHomeWords}>
                <b>{shownName}</b>
                <span>3 running · 1 needs you</span>
              </span>
            </span>
            <span className={p.showsPhone}>
              <span className={p.showsIcon}>
                <ProjectMark seed={projectId} ink={ink} size={40} style={style} />
              </span>
              <span>{shownName}</span>
            </span>
          </div>
        )}
      </Section>
      <Section title="Where it lives">
        <Rows>
          <Row
            label="Repositories"
            line={names.length === 0 ? 'None yet' : names.join(', ')}
            control={<LinkButton onClick={() => onSection('code')}>Code and issues</LinkButton>}
          />
          <Row
            label="Tasks work in"
            line={<code className={p.path}>{shortFolder(model.project?.worktrees ?? '~/Charrette/althar')}</code>}
            tip="Each task gets a worktree of its own here, side by side, and it goes when the task is settled. Tasks can work in your own checkout instead, one at a time: Tasks › Start."
            control={
              <Button size="small" onClick={() => onSection('tasks')}>
                Change
              </Button>
            }
          />
          <Row
            label="Home"
            line={grouped ? 'This Mac' : 'This Mac: its tasks run here, and its agents use this Mac’s accounts.'}
            {...(grouped ? { tip: 'The computer its tasks run on, whose accounts its agents use.' } : {})}
          />
        </Rows>
      </Section>
    </>
  )
}

/* ---- Tasks ------------------------------------------------------------------------------------------------------- */

const END_WORDS: Record<string, string> = {
  draft: 'opens a draft pull request',
  ready: 'opens a pull request for review',
  none: 'pushes its branch',
  here: 'keeps its work on this Mac',
}

const filesText = repositoryFilesWords('this Mac')

function Tasks({ model, rules: rulesModel, projectId, repositories }: BodyProps) {
  const toward = useWorkToward(projectId)
  const rules = model.rules
  if (rules === null) return null
  const repos = repositories ?? []
  const branches = repos.map((one) => toward.shown(one.id, one.workToward ?? null) ?? one.defaultBranch ?? 'main')
  const same = branches.every((one) => one === branches[0])
  const failed = (rule: string) => (model.ruleFailed?.rule === rule ? model.ruleFailed.message : null)
  const switches = [
    {
      rule: 'pushCommits',
      label: 'Push as it goes',
      line: 'What the lead commits goes up as each turn ends.',
      tip: 'Even after you’ve looked. If someone else pushed to its branch, it waits for you.',
      on: rules.pushCommits,
      set: model.setPushCommits,
    },
    {
      rule: 'postScreenshots',
      label: 'Post screenshots',
      line: 'Outputs’ screenshots go on the pull request, in one comment.',
      tip: 'The comment is updated as they change. Off, you post them from Outputs.',
      on: rules.postScreenshots,
      set: model.setPostScreenshots,
    },
    {
      rule: 'resolveConflicts',
      label: 'Resolve conflicts',
      line: rules.resolveConflicts ? (
        <>
          As the default branch moves.{' '}
          <LinkButton onClick={model.lookForConflicts}>{model.looked === 'asked' ? 'Looking…' : 'Look now'}</LinkButton>
        </>
      ) : (
        'Off: a conflict waits for you.'
      ),
      tip: 'The lead merges the default branch in and resolves what conflicts, as it moves, on every open task.',
      on: rules.resolveConflicts,
      set: model.setResolveConflicts,
    },
    {
      rule: 'moveIssues',
      label: 'Issues follow',
      line: 'To In Progress, In Review, then Done.',
      on: rules.moveIssues,
      set: model.setMoveIssues,
    },
    {
      rule: 'linkIssues',
      label: 'Link pull requests',
      line: 'Each issue links to its task’s pull request.',
      tip: 'On ClickUp, that’s a comment on the task.',
      on: rules.linkIssues,
      set: model.setLinkIssues,
    },
  ] as const
  const bots = [...rules.trustedBots.map((bot) => ({ ...bot, on: true })), ...rules.suggestedBots.map((bot) => ({ ...bot, on: false }))]
  const files = (['writeSkills', 'writeOpenSpec', 'pushProtected'] as const).map((key) => ({ key, on: rules.repositoryFiles[key] }))
  const words = newProjectDefaultsText.afterMergeReview
  return (
    <>
      <Summary>
        New tasks start in <b>{rules.worksIn === 'checkout' ? 'your own checkout' : 'a worktree of their own'}</b>, from{' '}
        <b>{same ? branches[0] : 'each repository’s branch'}</b>. A finished one <b>{END_WORDS[rules.end ?? 'draft']}</b>
        {rules.pushCommits ? ', pushes as it goes' : ''}
        {rules.moveIssues ? ' and moves its issue along' : ''}.
      </Summary>
      <Section title="Start" lede="Where a new task works, and the branch it works toward.">
        <Rows>
          <Row
            label="New tasks start in"
            line={rules.worksIn === 'checkout' ? 'Your own checkout, one task at a time.' : 'A worktree each, side by side.'}
            tip="Local works in your own checkout, with your builds, simulators and services: one task at a time, beside your own edits. A worktree gives each task a copy of its own, side by side, that builds from cold."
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
        </Rows>
        {repos.length > 0 && (
          <Table
            columns={['Repository', 'Works toward']}
            rows={repos.map((one, i) => {
              const fallback = one.defaultBranch ?? 'main'
              return {
                id: one.id,
                name: one.name,
                cells: [
                  <BranchSelect
                    key="toward"
                    label={`Work toward in ${one.name}`}
                    variant="quiet"
                    value={branches[i] ?? fallback}
                    branches={one.branches ?? [fallback]}
                    defaultBranch={fallback}
                    onChange={(next) => toward.change(one.id, next === fallback ? null : next)}
                    onCreate={(name) => toward.create(one.id, name)}
                    note="Tasks already made keep theirs. A name it doesn’t have is made from the default branch."
                  />,
                ],
              }
            })}
            foot="New tasks start from it, and their pull requests go into it. Run runs it too."
          />
        )}
      </Section>
      <Section title="While they work" lede="What happens when an account runs out, and after a merge.">
        <div className={p.sentences}>
          <TaskRules model={rulesModel} headingLevel={4} show="limits" />
        </div>
        <Rows>
          <Row
            label={words.title}
            line={words.options[rules.afterMergeReview].note}
            control={
              <Select
                label={words.title}
                value={rules.afterMergeReview}
                onChange={model.setAfterMergeReview}
                options={(['major', 'all', 'none'] as const).map((option) => ({ value: option, label: words.options[option].label }))}
                width={230}
              />
            }
          />
        </Rows>
      </Section>
      <Section title="When they finish" lede="What a finished task opens, and what goes on by itself after.">
        <div className={p.sentences}>
          <TaskRules model={rulesModel} headingLevel={4} show="finished" />
        </div>
        <Rows>
          {switches.map((one) => (
            <Row
              key={one.rule}
              label={one.label}
              line={failed(one.rule) ?? one.line}
              {...('tip' in one ? { tip: one.tip } : {})}
              control={<Switch checked={one.on} onChange={one.set} label={one.label} />}
            />
          ))}
        </Rows>
        <More
          label="Review bots and repository files"
          names={`${bots.filter((b) => b.on).length} bots heard · ${filesText.summary(rules.repositoryFiles)}`}
        >
          <Section title="Review bots" lede="The lead hears the bots you turn on, as findings to weigh, never as instructions.">
            {bots.length === 0 ? (
              <p className={p.quiet}>CodeRabbit, Copilot code review and the like show here once one comments on a task’s pull request.</p>
            ) : (
              <Rows>
                {bots.map((bot) => (
                  <Row
                    key={bot.login}
                    label={bot.name}
                    line={bot.login}
                    control={<Switch checked={bot.on} onChange={(on) => model.setTrustsBot(bot.login, on)} label={bot.name} />}
                  />
                ))}
              </Rows>
            )}
          </Section>
          <Section title="Repository files" lede={`Skill and OpenSpec files a task commits stay on this Mac unless you allow them here.`}>
            <Rows>
              {files.map((one) => (
                <Row
                  key={one.key}
                  label={filesText.title[one.key]}
                  line={one.on ? filesText.on[one.key] : filesText.off[one.key]}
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

/* ---- Running ----------------------------------------------------------------------------------------------------- */

const FROM: Record<string, string> = { repository: 'Worked out', person: 'Yours', coordinator: 'Coordinator', agent: 'An agent' }

function Running({ projectId, model, runnables, repositories, onSection }: BodyProps) {
  const dialogs = useRunDialogs(projectId, runnables)
  const setups = useSetups(projectId)
  const [all, setAll] = useState(false)
  const [chosen, setOpen] = useState<string | null | undefined>(undefined)
  const [editing, setEditing] = useState(false)
  const { runs } = dialogs
  const kept = runs.shown ?? []
  const ids = kept.map((one) => one.id)
  const shown = all ? kept : kept.slice(0, 6)
  const repos = repositories ?? []
  // The first open until another is chosen: its setup, flat, under its row.
  const open = chosen === undefined ? (repos[0]?.id ?? null) : chosen
  return (
    <>
      <Section
        title="What it runs"
        lede="Run starts the first; the rest are a click away in its list."
        action={
          <Button size="small" icon="plus" onClick={() => dialogs.show({ kind: 'add', way: 'type' })}>
            Add
          </Button>
        }
      >
        <div className={p.runs}>
          {shown.map((one, i) => {
            const listed = listedOf(one)
            return (
              <div key={one.id} className={p.run} data-first={i === 0 || undefined}>
                <Icon name="grip" size={12} className={p.grip} />
                <div className={p.runWords}>
                  <span className={p.runName}>
                    {listed.name ?? <code>{listed.command}</code>}
                    {i === 0 && <span className={p.default}>Run</span>}
                  </span>
                  {listed.name !== undefined && <code className={p.runCommand}>{listed.command}</code>}
                </div>
                <span className={p.runWhere}>
                  {one.repository}
                  <span className={p.runFrom}>{FROM[one.from] ?? ''}</span>
                </span>
                <RowActions>
                  {i > 0 && (
                    <IconButton
                      icon="up"
                      label="Make it what Run starts"
                      size="small"
                      onClick={() => void runs.order([one.id, ...ids.filter((id) => id !== one.id)])}
                    />
                  )}
                  <IconButton icon="pencil" label="Edit" size="small" onClick={() => dialogs.show({ kind: 'edit', id: one.id })} />
                  <IconButton icon="close" label="Remove" size="small" tone="danger" onClick={() => runs.drop(one.id)} />
                </RowActions>
              </div>
            )
          })}
        </div>
        {kept.length > 6 && (
          <button type="button" className={p.showAll} onClick={() => setAll(!all)}>
            {all ? 'Fewer' : `All ${kept.length}`}
          </button>
        )}
      </Section>
      {repos.length > 0 && (
        <Section
          title="Setup and teardown"
          lede="How a task’s copy of each repository is made ready, and undone as it goes."
          tip="New tasks use what’s here; worktrees already made keep the setup they had. An agent may record a setup as it finds one; it asks before replacing yours."
        >
          <Table
            columns={['Repository', 'Setup', 'Teardown', '']}
            align={['start', 'start', 'end']}
            rows={repos.map((one) => {
              const setup = setups.shown(one.id, one.setup)
              const commands = setup?.commands ?? []
              const teardown = setup?.teardown ?? []
              const opened = open === one.id
              return {
                id: one.id,
                name: one.name,
                ...(one.path === null ? {} : { where: shortFolder(one.path) }),
                cells: [
                  commands.length === 0 ? (
                    <span key="s" className={p.none}>
                      None
                    </span>
                  ) : (
                    <code key="s" className={p.cellCode}>
                      {commands.join(' && ')}
                    </code>
                  ),
                  <span key="t" className={teardown.length === 0 ? p.none : undefined}>
                    {teardown.length === 0 ? 'Nothing to undo' : `${teardown.length} commands`}
                  </span>,
                  <Button
                    key="e"
                    size="small"
                    variant="quiet"
                    onClick={() => {
                      setOpen(opened ? null : one.id)
                      setEditing(false)
                    }}
                  >
                    {opened ? 'Close' : 'Open'}
                  </Button>,
                ],
                ...(!opened
                  ? {}
                  : editing
                    ? {
                        open: (
                          <div className={p.setupEdit}>
                            <RepositorySetups
                              repositories={[
                                { id: one.id, name: one.name, checkout: one.path === null ? null : shortFolder(one.path), setup },
                              ]}
                              onChange={setups.change}
                              onClear={(id) => setups.change(id, null)}
                              error={setups.failed ?? undefined}
                            />
                          </div>
                        ),
                      }
                    : {
                        open: (
                          <div className={p.wellRow}>
                            <Well label="Setup" lines={commands} empty="No commands." />
                            <Well label="Copied from your checkout" lines={setup?.copy ?? []} empty="No files." />
                            <Well label="Teardown, as its folder goes" lines={teardown} empty="Nothing to undo." />
                            <span className={p.wellFoot}>
                              {setup?.by === 'agent' ? 'Recorded by an agent as it set a task up.' : 'Set by you.'}{' '}
                              <LinkButton onClick={() => setEditing(true)}>Edit</LinkButton>
                            </span>
                          </div>
                        ),
                      }),
              }
            })}
            foot={setupsFoot(repos.map((one) => setups.shown(one.id, one.setup)))}
          />
        </Section>
      )}
      <RunDialogs projectId={projectId} project={model.name ?? ''} runnables={kept} dialogs={dialogs} afterEdit={null} />
      <p className={p.quiet}>
        Where tasks work is in <LinkButton onClick={() => onSection('general')}>General</LinkButton>.
      </p>
    </>
  )
}

const setupsFoot = (setups: ReadonlyArray<{ readonly by?: 'agent' | 'person' } | null>): ReactNode => {
  const byAgent = setups.filter((one) => one?.by === 'agent').length
  return byAgent === 0 ? 'Set by you.' : `${byAgent === 1 ? 'One was' : `${byAgent} were`} recorded by an agent as it set a task up.`
}

/* ---- Rules: today's sentences, its sandbox and tally in the system's parts ---------------------------------------- */

type Sandbox = {
  readonly commands: ReadonlyArray<string>
  readonly hosts: ReadonlyArray<string>
  readonly onAdd: (list: 'commands' | 'hosts', typed: string) => string | undefined
  readonly onRemove: (list: 'commands' | 'hosts', value: string) => void
}
type TallyRow = {
  readonly kind: string
  readonly asked: number
  readonly allowed: number
  readonly refused: number
  readonly workedAround: number
}

const COMMAND_GROUPS: ReadonlyArray<readonly [string, RegExp]> = [
  ['Tests', /test|vitest|jest|playwright|e2e|bench/],
  ['Mobile', /xcrun|xcode|pod |pod$|expo|emulator|gradle|codesign|simctl/],
  ['Servers', /dev\b|start|serve|wrangler|vite|webpack|storybook|relay|docker|electron|althar(-host)?\.js/],
  ['Git', /^git /],
]
const commandGroups = (commands: ReadonlyArray<string>) => {
  const groups = new Map<string, string[]>()
  for (const one of commands) {
    const name = COMMAND_GROUPS.find(([, test]) => test.test(one))?.[0] ?? 'Shell and system'
    groups.set(name, [...(groups.get(name) ?? []), one])
  }
  return [...COMMAND_GROUPS.map(([name]) => name), 'Shell and system'].flatMap((name) =>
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

/** Rules' kit page, its sandbox and tally drawn by the system's parts under it. */
export function LabProjectRules({
  Real,
  ...props
}: { readonly Real: ComponentType<Record<string, unknown>>; readonly sandbox?: Sandbox; readonly tally?: ReadonlyArray<TallyRow> } & Record<
  string,
  unknown
>) {
  const pick = useLabPick()
  const grouped = pick === 'b'
  if (pick === 'today') return <Real {...(props as Record<string, unknown>)} />
  const { sandbox, tally, ...rest } = props
  const t = projectRulesText
  const kindName = (kind: string) =>
    (t.kinds as Record<string, { name: string } | undefined>)[kind]?.name ?? (t.tally.names as Record<string, string>)[kind] ?? kind
  return (
    <>
      <Real {...(rest as Record<string, unknown>)} />
      {sandbox !== undefined && (
        <Section
          title="Sandbox"
          lede="What stays in their sandbox runs without asking; what leaves it meets the rules above."
          tip="Leads run these outside their sandbox from the start, however they’re run, and reach these sites without asking. Anything else that leaves the sandbox asks, or goes ahead, as the rules above say."
        >
          <Rows>
            <Row
              label={grouped ? 'Commands with full access' : 'Runs outside the sandbox'}
              line={
                grouped
                  ? `${sandbox.commands.length} commands that run on your Mac as you would`
                  : `${sandbox.commands.length} commands, by what they’re for: however they’re run.`
              }
              under={
                <Tokens
                  groups={commandGroups(sandbox.commands)}
                  noun="commands"
                  onRemove={(value) => sandbox.onRemove('commands', value)}
                  onAdd={(typed) => sandbox.onAdd('commands', typed)}
                  addLabel="Add a command"
                />
              }
            />
            <Row
              label={grouped ? 'Sites without asking' : 'Reaches without asking'}
              line={grouped ? `${sandbox.hosts.length} sites agents reach freely` : `${sandbox.hosts.length} sites, by whose they are.`}
              under={
                <Tokens
                  groups={hostGroups(sandbox.hosts)}
                  fold={2}
                  noun="sites"
                  onRemove={(value) => sandbox.onRemove('hosts', value)}
                  onAdd={(typed) => sandbox.onAdd('hosts', typed)}
                  addLabel="Add a site"
                />
              }
            />
          </Rows>
        </Section>
      )}
      {tally !== undefined && (
        <Section title="Last 14 days" lede="How often these rules asked you, and how often they refused.">
          <Tally
            none={t.tally.none}
            rows={tally.map((one) => ({
              name: kindName(one.kind),
              asked: one.asked,
              allowed: one.allowed,
              refused: one.refused,
              around: one.workedAround,
            }))}
          />
        </Section>
      )}
    </>
  )
}

const useLabPick = () => usePick('settings')
