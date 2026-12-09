import { useEffect, useRef, useState } from 'react'

import { Composer } from '@althar/ui/composer'
import { Icon, ProjectMark } from '@althar/ui/foundations'
import type { ProjectRef } from '@althar/ui/home'
import { Button, LinkButton, LiveDot, Menu, MenuItem, MenuSeparator } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { chatStore, tellCoordinator, useChats } from '../chats/engine'
import { NEXT } from '../extra'
import { ChatMoves, ChatPane, ChatPicker, Frame, Needs, Section } from '../Frame'
import { PROJECT_REFS } from '../projects'
import s from './Start.module.css'

/*
 * E · Start: the home as where work begins. One composer, and beside its model, where it goes: a project, whose
 * coordinator takes it from there (the window goes to its conversation, the words sent), or This Mac, a chat on no
 * project that opens here. Under what needs you, what's ready to start across the projects: issues assigned to you,
 * a plan you held, a task kept for later, each started with one press, at once.
 */

type Where = { kind: 'project'; project: ProjectRef } | { kind: 'mac' }

export function Start({ props }: { props: HomeProps }) {
  useChats()
  const [where, setWhere] = useState<Where>({ kind: 'project', project: PROJECT_REFS[0]! })
  const [value, setValue] = useState('')
  const [chat, setChat] = useState<string | null>(null)
  const [started, setStarted] = useState<ReadonlySet<string>>(new Set())
  const field = useRef<HTMLTextAreaElement>(null)
  useEffect(() => field.current?.focus(), [])
  const open = chat === null ? undefined : chatStore.get(chat)
  const projects = props.projects.map((one) => one.project)

  const picker = (
    <span className={s.pickers}>
      <Menu
        label="Where it goes"
        placement="below"
        align="start"
        trigger={
          <button type="button" className={s.where}>
            {where.kind === 'mac' ? (
              <Icon name="computer" size={14} />
            ) : (
              <ProjectMark seed={where.project.seed} ink={where.project.ink} size={14} />
            )}
            <span>{where.kind === 'mac' ? 'This Mac' : where.project.name}</span>
            <Icon name="chevronD" size={12} className={s.caret} />
          </button>
        }
      >
        {PROJECT_REFS.map((project) => (
          <MenuItem
            key={project.seed}
            lead={<ProjectMark seed={project.seed} ink={project.ink} size={16} />}
            description="Its coordinator plans it"
            onSelect={() => setWhere({ kind: 'project', project })}
          >
            {project.name}
          </MenuItem>
        ))}
        <MenuSeparator />
        <MenuItem icon="computer" description="A chat on no project" onSelect={() => setWhere({ kind: 'mac' })}>
          This Mac
        </MenuItem>
      </Menu>
      <ChatPicker />
    </span>
  )

  if (open !== undefined)
    return (
      <Frame props={props}>
        <div className={s.open}>
          <div className={s.back}>
            <LinkButton onClick={() => setChat(null)}>
              <Icon name="chevronL" size={12} /> Home
            </LinkButton>
          </div>
          <div className={s.pane}>
            <ChatPane
              threadId={open.threadId}
              onBack={() => setChat(null)}
              bar={
                <ChatMoves
                  projects={projects}
                  onTask={(project) => {
                    chatStore.move(open.threadId, project.name)
                    setChat(null)
                  }}
                  onClear={() => {
                    chatStore.clear(open.threadId)
                    setChat(null)
                  }}
                />
              }
            />
          </div>
        </div>
      </Frame>
    )

  return (
    <Frame props={props}>
      <div className={s.ask}>
        <Composer
          className={s.composer}
          value={value}
          onChange={setValue}
          inputRef={field}
          placeholder={where.kind === 'mac' ? 'Ask anything' : `What should ${where.project.name} do?`}
          picker={picker}
          onSubmit={(text) => {
            const said = text.trim()
            if (said === '') return
            setValue('')
            if (where.kind === 'mac') return setChat(chatStore.start(said).threadId)
            tellCoordinator(where.project.seed, said)
            props.onTalk?.(where.project.seed)
          }}
        />
      </div>
      <Needs needs={props.needs ?? []} />
      <Section title="Ready to start">
        <ul className={s.rows}>
          {NEXT.map((one) => {
            const project = PROJECT_REFS.find((p) => p.seed === one.project)!
            const going = started.has(one.id)
            return (
              <li key={one.id} className={s.row}>
                <ProjectMark seed={project.seed} ink={project.ink} size={18} />
                <span className={s.words}>
                  <span className={s.what}>
                    {one.key !== null && <span className={s.key}>{one.key}</span>}
                    {one.what}
                  </span>
                  <span className={s.from}>{one.from}</span>
                </span>
                {going ? (
                  <span className={s.going}>
                    <LiveDot /> Started
                  </span>
                ) : (
                  <Button size="small" className={s.start} onClick={() => setStarted((now) => new Set([...now, one.id]))}>
                    Start
                  </Button>
                )}
              </li>
            )
          })}
        </ul>
      </Section>
    </Frame>
  )
}
