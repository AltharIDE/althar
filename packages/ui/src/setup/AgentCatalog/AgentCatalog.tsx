import { type ReactNode, useEffect, useId, useRef, useState } from 'react'

import { words } from '@althar/words'

import { Button } from '../../primitives/Button/Button'
import type { HeadingLevel } from '../../primitives/Heading/Heading'
import { Dialog } from '../../primitives/Dialog/Dialog'
import { Field, FieldArea, FieldError } from '../../primitives/Field/Field'
import { Problem } from '../../primitives/Problem/Problem'
import { SettingGroup } from '../Preferences/Preferences'
import { SettingItem, SettingItems } from '../SettingParts/SettingItem'
import s from './AgentCatalog.module.css'
import { CatalogPicker } from './CatalogPicker'

export interface AcpConnectionDraft {
  readonly id: string
  readonly name: string
  readonly command: string
  readonly args: ReadonlyArray<string>
  readonly env?: Readonly<Record<string, string>>
  readonly mode: string | null
  readonly readerMode: string | null
  readonly modeOption: string
  readonly modelOption: string
  readonly effortOption: string | null
  readonly held: Readonly<Record<string, string>>
  readonly registryId: string | null
  readonly registryVersion: string | null
}

export interface CatalogAgent {
  readonly id: string
  readonly name: string
  readonly description: string
  readonly problem?: string | undefined
  readonly version: string | null
  readonly guide: string | null
  readonly command: string | null
  readonly args: ReadonlyArray<string>
  readonly env?: Readonly<Record<string, string>>
  readonly modeOption?: string
  readonly mode: string | null
  readonly readerMode: string | null
}

export interface SavedAcpConnection {
  readonly connection: AcpConnectionDraft
  readonly state: 'unchecked' | 'checking' | 'ready' | 'failed'
  readonly reason: string | null
  readonly version: string | null
}

export interface AgentCatalogProps {
  active?: boolean
  items: ReadonlyArray<CatalogAgent>
  connections: ReadonlyArray<SavedAcpConnection>
  refreshing?: boolean
  problem?: string | null
  error?: string | null
  saving?: boolean
  onRefresh: () => void
  onSave: (connection: AcpConnectionDraft, saved?: () => void) => void
  onCheck: (id: string) => void
  onRemove: (id: string) => void
  onGuide: (url: string) => void
  /** The rank of the section's name. */
  headingLevel?: HeadingLevel
  /** First in the section, over the commands added: the agents the app runs that aren't on the computer yet, to install. */
  children?: ReactNode
}

const said = words.kit.setup.agentCatalog

/** Registry discovery and saved commands. The host owns execution and compatibility results. */
export function AgentCatalog({
  active = true,
  items,
  connections,
  refreshing = false,
  problem,
  error,
  saving = false,
  onRefresh,
  onSave,
  onCheck,
  onRemove,
  onGuide,
  headingLevel = 2,
  children,
}: AgentCatalogProps) {
  const [browse, setBrowse] = useState(false)
  const [draft, setDraft] = useState<AcpConnectionDraft | null>(null)
  const add = (item?: CatalogAgent) => {
    setBrowse(false)
    setDraft({
      id: `acp-${crypto.randomUUID()}`,
      name: item?.name ?? '',
      command: item?.command ?? '',
      args: item?.args ?? [],
      env: item?.env ?? {},
      mode: item === undefined ? 'default' : item.mode,
      readerMode: item === undefined ? 'default' : item.readerMode,
      modeOption: item?.modeOption ?? 'mode',
      modelOption: 'model',
      effortOption: null,
      held: {},
      registryId: item?.id ?? null,
      registryVersion: item?.version ?? null,
    })
  }
  // Each saved command, as a module: how its check stands; checked, at its end, until it is ready for work.
  return (
    <SettingGroup
      title={said.title}
      headingLevel={headingLevel}
      note={connections.length === 0 ? said.intro : said.introAndChecks}
      action={
        <>
          <Button
            size="small"
            variant="quiet"
            onClick={() => {
              setBrowse(true)
              onRefresh()
            }}
          >
            {said.browse}
          </Button>
          <Button size="small" variant="quiet" icon="plus" onClick={() => add()}>
            {said.addCommand}
          </Button>
        </>
      }
    >
      {children}
      {error != null && <Problem>{error}</Problem>}
      {connections.length > 0 && (
        <SettingItems label={said.added}>
          {connections.map((saved) => {
            const checking = saved.state === 'checking'
            const check = (
              <Button size="small" onClick={() => onCheck(saved.connection.id)}>
                {said.check}
              </Button>
            )
            return (
              <SettingItem
                key={saved.connection.id}
                icon="terminal"
                name={saved.connection.name}
                detail={
                  <span role={checking ? 'status' : undefined} className={saved.state === 'failed' ? s.failed : undefined}>
                    {said.state[saved.state]}
                    {saved.version === null ? '' : ` · ${saved.version}`}
                  </span>
                }
                actions={
                  <>
                    {saved.state === 'ready' && check}
                    {!checking && (
                      <Button size="small" variant="quiet" onClick={() => setDraft(saved.connection)}>
                        {said.edit}
                      </Button>
                    )}
                    <Button size="small" variant="quiet" onClick={() => onRemove(saved.connection.id)}>
                      {checking ? said.cancelAndRemove : said.remove}
                    </Button>
                  </>
                }
                // Not yet checked, or checked and refused: its check stays in view.
                {...(saved.state === 'unchecked' || saved.state === 'failed' ? { control: check } : {})}
              />
            )
          })}
        </SettingItems>
      )}
      {/* Why a check failed, each said under the list by the command it is about. */}
      {connections.flatMap((saved) =>
        saved.reason === null
          ? []
          : [
              <Problem key={saved.connection.id} size="small">
                {said.reason(saved.connection.name, saved.reason)}
              </Problem>,
            ],
      )}
      {browse && active && (
        <CatalogPicker
          items={items}
          refreshing={refreshing}
          problem={problem}
          onClose={() => setBrowse(false)}
          onConnect={add}
          onCustom={() => add()}
          onRefresh={onRefresh}
          onGuide={onGuide}
        />
      )}
      {draft !== null && (
        <ConnectionForm
          active={active}
          key={draft.id}
          initial={draft}
          saving={saving}
          error={error}
          onClose={() => setDraft(null)}
          onSave={onSave}
        />
      )}
    </SettingGroup>
  )
}

function ConnectionForm({
  active,
  initial,
  saving,
  error,
  onClose,
  onSave,
}: {
  active: boolean
  initial: AcpConnectionDraft
  saving: boolean
  error: string | null | undefined
  onClose: () => void
  onSave: (draft: AcpConnectionDraft, saved: () => void) => void
}) {
  const id = useId()
  const [draft, setDraft] = useState(initial)
  const [args, setArgs] = useState(JSON.stringify(initial.args))
  const [held, setHeld] = useState(JSON.stringify(initial.held))
  const [environment, setEnvironment] = useState(JSON.stringify(initial.env ?? {}))
  const [invalid, setInvalid] = useState<{ field: string; message: string } | null>(null)
  const field = (name: string) => `${id}-${name}`
  // As it is written now, for the save's end: none once it is closed, and another may be open.
  const written = useRef<string | null>(null)
  const writing = JSON.stringify([draft, args, held, environment])
  useEffect(() => {
    written.current = writing
    return () => void (written.current = null)
  }, [writing])
  const submit = () => {
    const fail = (name: string, message: string) => {
      setInvalid({ field: name, message })
      const element = document.getElementById(field(name))
      const details = element?.closest('details')
      if (details !== null && details !== undefined) details.open = true
      element?.focus()
    }
    if (draft.name.trim() === '') {
      fail('name', said.needsName)
      return
    }
    if (draft.command.trim() === '') {
      fail('command', said.needsCommand)
      return
    }
    let argv: unknown
    let holds: unknown
    try {
      argv = JSON.parse(args) as unknown
    } catch {
      fail('args', said.argsNotJson)
      return
    }
    if (!Array.isArray(argv) || !argv.every((arg) => typeof arg === 'string')) {
      fail('args', said.argNotString)
      return
    }
    try {
      holds = JSON.parse(held) as unknown
    } catch {
      fail('held', said.heldNotJson)
      return
    }
    if (
      holds === null ||
      typeof holds !== 'object' ||
      Array.isArray(holds) ||
      !Object.values(holds).every((value) => typeof value === 'string')
    ) {
      fail('held', said.heldNotString)
      return
    }
    setInvalid(null)
    let env: unknown
    try {
      env = JSON.parse(environment) as unknown
    } catch {
      fail('env', said.envNotJson)
      return
    }
    if (
      env === null ||
      typeof env !== 'object' ||
      Array.isArray(env) ||
      !Object.entries(env).every(([key, value]) => /^[A-Za-z_][A-Za-z0-9_]*$/.test(key) && typeof value === 'string')
    ) {
      fail('env', said.envInvalid)
      return
    }
    onSave(
      {
        ...draft,
        name: draft.name.trim(),
        command: draft.command.trim(),
        args: argv as string[],
        env: env as Record<string, string>,
        held: holds as Record<string, string>,
      },
      // Written in since, it stays open, to be saved too.
      () => {
        if (written.current === writing) onClose()
      },
    )
  }
  const input = (key: 'name' | 'command' | 'mode' | 'readerMode' | 'modeOption' | 'modelOption' | 'effortOption', label: string) => (
    <label className={s.field} htmlFor={field(key)}>
      {label}
      <Field
        id={field(key)}
        value={draft[key] ?? ''}
        invalid={invalid?.field === key}
        aria-describedby={invalid?.field === key ? field('error') : undefined}
        onChange={(event) =>
          setDraft({
            ...draft,
            [key]: event.target.value === '' && ['mode', 'readerMode', 'effortOption'].includes(key) ? null : event.target.value,
          })
        }
      />
    </label>
  )
  if (!active) return null
  return (
    <Dialog
      title={initial.name === '' ? said.addTitle : said.connectTitle(initial.name)}
      description={said.formNote}
      width={560}
      tall
      onClose={onClose}
      onSubmit={submit}
      actions={
        <>
          <Button variant="quiet" onClick={onClose}>
            {said.close}
          </Button>
          <Button type="submit" busy={saving}>
            {said.save}
          </Button>
        </>
      }
    >
      {input('name', said.name)}
      {input('command', said.executable)}
      <label className={s.field} htmlFor={field('args')}>
        {said.arguments}
        <FieldArea
          id={field('args')}
          className={s.code}
          rows={2}
          value={args}
          invalid={invalid?.field === 'args'}
          aria-describedby={invalid?.field === 'args' ? field('error') : undefined}
          onChange={(event) => setArgs(event.target.value)}
        />
      </label>
      <div className={s.pair}>
        {input('mode', said.mode)}
        {input('readerMode', said.readerMode)}
      </div>
      <p className={s.note}>{said.modeNote}</p>
      <details>
        <summary>{said.sessionOptions}</summary>
        <div className={s.options}>
          <label className={s.field} htmlFor={field('env')}>
            {said.environment}
            <FieldArea
              id={field('env')}
              className={s.code}
              rows={2}
              value={environment}
              invalid={invalid?.field === 'env'}
              aria-describedby={invalid?.field === 'env' ? field('error') : undefined}
              onChange={(event) => setEnvironment(event.target.value)}
            />
          </label>
          {input('modeOption', said.modeOption)}
          {input('modelOption', said.modelOption)}
          {input('effortOption', said.effortOption)}
          <label className={s.field} htmlFor={field('held')}>
            {said.held}
            <FieldArea
              id={field('held')}
              className={s.code}
              rows={2}
              value={held}
              invalid={invalid?.field === 'held'}
              aria-describedby={invalid?.field === 'held' ? field('error') : undefined}
              onChange={(event) => setHeld(event.target.value)}
            />
          </label>
        </div>
      </details>
      {invalid !== null && <FieldError id={field('error')}>{invalid.message}</FieldError>}
      {error != null && <Problem>{error}</Problem>}
    </Dialog>
  )
}
