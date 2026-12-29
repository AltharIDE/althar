import { useId, useState } from 'react'
import { Icon } from '@althar/ui/foundations'
import { Button, Caret, Disclosure, DisclosureTrigger, Field, Fold, Problem } from '@althar/ui/primitives'
import { words } from '@althar/words'

import type { CheckedWorkspace, WorkspacesHost, SshRemoteWorkspace, SshWorkspaceTarget } from '../../../workspaces/workspaces'
import { Identity, type Options, OptionFields, optionsOf, Refusal, targetOf, useConnect, Working } from './ConnectWorkspace'
import { workspaceProblem, hostOf, nameFrom } from './useWorkspaces'
import s from './Workspaces.module.css'

/*
 * A saved workspace's connection, changed: the host checked first, and kept only
 * where it still has the same workspace. A host with another workspace isn't this one
 * any more: it can be saved beside it instead, without opening it.
 */

const text = words.app.connections.editConnection

const sameTarget = (a: SshWorkspaceTarget, b: SshWorkspaceTarget) =>
  a.target === b.target && a.profile === b.profile && a.launcher === b.launcher && a.configFile === b.configFile && a.port === b.port

export const useEdit = (workspaces: WorkspacesHost, workspace: SshRemoteWorkspace) => {
  // What is kept: the saved connection, or the one just kept, ahead of main saying so.
  const [kept, setKept] = useState<SshWorkspaceTarget>(workspace.ssh)
  const [was, setWas] = useState(workspace.ssh)
  if (!sameTarget(workspace.ssh, was)) {
    setWas(workspace.ssh)
    setKept(workspace.ssh)
  }
  const form = useConnect(workspaces, undefined, { target: workspace.ssh.target, options: optionsOf(workspace.ssh) })
  const baseline = optionsOf(kept)
  const dirty =
    form.target.trim() !== kept.target ||
    (Object.keys(baseline) as Array<keyof Options>).some((key) => form.options[key].trim() !== baseline[key])
  const [same, setSame] = useState(false)
  const [savedNew, setSavedNew] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const other =
    form.phase === 'checked' && form.checked !== null && form.checked.workspaceId !== workspace.workspaceId ? form.checked : null
  /** A check that found the same workspace: its connection is kept at once, and main catches up behind. */
  const keep = (checked: CheckedWorkspace, next: SshWorkspaceTarget) => {
    if (checked.workspaceId !== workspace.workspaceId) return
    const previous = kept
    setKept(next)
    setSame(true)
    void workspaces.change(workspace.id, checked.checkId).catch((error: unknown) => {
      setKept((current) => (current === next ? previous : current))
      setSame(false)
      setProblem(workspaceProblem(error))
    })
  }
  const touched = () => {
    setSame(false)
    setSavedNew(null)
    setProblem(null)
  }
  return {
    form: {
      ...form,
      setTarget: (value: string) => {
        touched()
        form.setTarget(value)
      },
      setOption: (key: keyof Options, value: string) => {
        touched()
        form.setOption(key, value)
      },
    },
    dirty,
    checking: form.phase === 'checking',
    same,
    other,
    savedNew,
    problem,
    save: () => {
      touched()
      const next = targetOf(form.target, form.options)
      form.check((checked) => keep(checked, next))
    },
    saveNew: () => {
      if (other === null) return
      const name = nameFrom(form.target)
      setSavedNew(name)
      form.reset(kept.target, optionsOf(kept))
      void workspaces.save(other.checkId, name).catch((error: unknown) => {
        setSavedNew(null)
        setProblem(workspaceProblem(error))
      })
    },
    reset: () => {
      touched()
      form.reset(kept.target, optionsOf(kept))
    },
  }
}
export type Editing = ReturnType<typeof useEdit>

/** The host and its options as the workspace has them, with what checking them found, and its identity beneath. */
export function ConnectionFields({ edit, workspace }: { edit: Editing; workspace: SshRemoteWorkspace }) {
  const id = useId()
  const { form } = edit
  const host = form.target.trim()
  const anyOption = Object.values(optionsOf(workspace.ssh)).some((value) => value !== '')
  return (
    <div className={s.connection}>
      <label className={s.field} htmlFor={`${id}-host`}>
        <span>{text.sshHost}</span>
        <Field
          id={`${id}-host`}
          // oxlint-disable-next-line jsx-a11y/no-autofocus -- Edit connection was pressed to change the host; its field takes the keys.
          autoFocus
          value={form.target}
          invalid={form.phase === 'refused'}
          spellCheck={false}
          autoComplete="off"
          maxLength={4096}
          data-own-escape
          onChange={(event) => edit.form.setTarget(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter' && edit.dirty) {
              event.preventDefault()
              edit.save()
            }
            if (event.key === 'Escape' && edit.dirty) {
              event.preventDefault()
              event.stopPropagation()
              edit.reset()
            }
          }}
        />
      </label>
      <Disclosure defaultOpen={anyOption}>
        <DisclosureTrigger>
          <button type="button" className={s.more}>
            {text.options} <Caret />
          </button>
        </DisclosureTrigger>
        <Fold bleed={false}>
          <OptionFields form={edit.form} />
        </Fold>
      </Disclosure>
      {edit.checking && <Working>{text.checking(hostOf(host))}</Working>}
      {form.phase === 'refused' && form.problem !== null && <Refusal problem={form.problem} />}
      {edit.problem !== null && <Refusal problem={edit.problem} />}
      {edit.other !== null && (
        <Problem
          size="small"
          action={
            <Button size="small" onClick={edit.saveNew}>
              {text.saveNew}
            </Button>
          }
        >
          {text.different(host, workspace.name, workspace.ssh.target)}
        </Problem>
      )}
      {edit.savedNew !== null && (
        <output className={s.kept}>
          <Icon name="check" size={13} />
          {text.savedNew(edit.savedNew)}
        </output>
      )}
      {edit.same && !edit.dirty && (
        <output className={s.kept}>
          <Icon name="check" size={13} />
          {text.same}
        </output>
      )}
      {edit.dirty && !edit.checking && (
        <span className={s.editActions}>
          <Button size="small" variant="quiet" onClick={edit.reset}>
            {text.cancel}
          </Button>
          {edit.other === null && (
            <Button size="small" variant="signal" onClick={edit.save}>
              {text.save}
            </Button>
          )}
        </span>
      )}
      <div className={s.identityRow}>
        <span className={s.label}>{text.identity}</span>
        <Identity workspaceId={workspace.workspaceId} />
      </div>
    </div>
  )
}
