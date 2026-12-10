import { useRef, useState } from 'react'

import { Icon, Light, ProjectMark } from '@althar/ui/foundations'
import type { ProjectRef } from '@althar/ui/home'
import { Menu, MenuRadioGroup, MenuRadioItem } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { MINUTE, useNow } from '../../../../src/renderer/shared/words/time'
import { chatStore, KEEP_DAYS, useChats } from '../chats/engine'
import { ChatComposer, ChatList, ChatMoves, ChatPane, Frame, movedWords, Needs } from '../Frame'
import { Above, type AboveKind } from './Above'
import s from './Centred.module.css'
import { IN_A_PROJECT, Ideas, ON_THIS_MAC, useIdea } from './Ideas'

/*
 * E · Centred: A, with the composer in the middle of the home and what needs you under it, Althar's light standing
 * at the foot. Its lower row says where what's asked goes: no project, a chat on This Mac that clears itself after a
 * week, or a project, where it starts there instead. The chats stay beside the projects, as A's.
 */

/** No project: a chat on This Mac. */
const NONE = 'none'

/** The idea as the composer offers it: a sentence of its own. */
const asAsked = (idea: string) => idea.charAt(0).toUpperCase() + idea.slice(1)

export function Centred({ props, above = 'none' }: { props: HomeProps; above?: AboveKind | 'ideas' }) {
  useChats()
  const now = useNow(true, MINUTE)
  const [open, setOpen] = useState<string | null>(null)
  const [moved, setMoved] = useState<string | null>(null)
  const [where, setWhere] = useState<string>(NONE)
  const chats = chatStore.open()
  const chat = open === null ? undefined : chatStore.get(open)
  const projects = props.projects.map((one) => one.project)
  const picked = props.projects.find((one) => one.project.seed === where)
  const [draft, setDraft] = useState('')
  const field = useRef<HTMLTextAreaElement>(null)
  const { idea, another } = useIdea(picked === undefined ? ON_THIS_MAC : IN_A_PROJECT, above === 'ideas' && draft === '')
  const suggestion =
    above === 'ideas' ? asAsked(idea) : picked === undefined ? 'Look around this Mac and see what space we can free up' : undefined

  /** Asks: on This Mac, a chat that opens; in a project, a task there, said so at the side. */
  const ask = (text: string) => {
    if (picked === undefined) {
      setMoved(null)
      setOpen(chatStore.start(text).threadId)
      return
    }
    const started = chatStore.start(text, { project: { id: picked.id, name: picked.project.name } })
    setMoved(movedWords(started.title, picked.project.name))
    setOpen(started.threadId)
  }

  const side = <ChatList chats={chats} open={open} now={now} onOpen={setOpen} onNew={() => setOpen(null)} moved={moved} />

  if (chat !== undefined)
    return (
      <Frame props={props} side={side}>
        <div className={s.open}>
          <ChatPane
            threadId={chat.threadId}
            onBack={() => setOpen(null)}
            bar={
              chat.project === undefined ? (
                <ChatMoves
                  projects={projects}
                  onTask={(project) => {
                    chatStore.move(chat.threadId, project.name)
                    setMoved(movedWords(chat.title, project.name))
                    setOpen(null)
                  }}
                  onClear={() => {
                    chatStore.clear(chat.threadId)
                    setOpen(null)
                  }}
                />
              ) : null
            }
          />
        </div>
      </Frame>
    )

  return (
    <Frame props={props} side={side}>
      <div className={s.fill}>
        {/* Glow's mark is the light: none at the foot. */}
        {above !== 'glow' && (
          <div className={s.lights} aria-hidden="true">
            <Light height={0.7} />
          </div>
        )}
        <div className={s.page}>
          <div className={s.middle}>
            {above === 'ideas' ? (
              <Ideas
                idea={idea}
                onTake={() => {
                  setDraft(asAsked(idea))
                  field.current?.focus()
                }}
                onAnother={another}
              />
            ) : (
              <Above kind={above} />
            )}
            <div className={s.box}>
              <ChatComposer
                className={s.composer}
                placeholder={picked === undefined ? 'Ask anything' : `Ask anything in ${picked.project.name}`}
                {...(suggestion === undefined ? {} : { suggestion })}
                value={draft}
                onChange={setDraft}
                fieldRef={field}
                where={<WherePick projects={projects} value={where} onChange={setWhere} />}
                onSend={ask}
              />
            </div>
          </div>
          <div className={s.below}>
            <Needs needs={props.needs ?? []} />
          </div>
        </div>
      </div>
    </Frame>
  )
}

/** Where what's asked goes: no project (a chat on This Mac), or one of the projects. */
function WherePick({ projects, value, onChange }: { projects: readonly ProjectRef[]; value: string; onChange: (value: string) => void }) {
  const project = projects.find((one) => one.seed === value)
  return (
    <Menu
      label="Where it goes"
      placement="below"
      align="start"
      width={288}
      trigger={
        <button type="button" className={s.where}>
          {project === undefined ? (
            <Icon name="computer" size={14} className={s.whereIcon} />
          ) : (
            <ProjectMark seed={project.seed} ink={project.ink} size={14} />
          )}
          <span className={s.whereName}>{project === undefined ? 'No project' : project.name}</span>
          <Icon name="chevronD" size={12} className={s.whereChevron} />
        </button>
      }
    >
      <MenuRadioGroup label="Where it goes" value={value} onChange={onChange}>
        <MenuRadioItem
          value={NONE}
          lead={<Icon name="computer" size={16} />}
          description={`A chat on This Mac, cleared after ${KEEP_DAYS} days`}
        >
          No project
        </MenuRadioItem>
        {projects.map((one) => (
          <MenuRadioItem key={one.seed} value={one.seed} lead={<ProjectMark seed={one.seed} ink={one.ink} size={16} />}>
            {one.name}
          </MenuRadioItem>
        ))}
      </MenuRadioGroup>
    </Menu>
  )
}
