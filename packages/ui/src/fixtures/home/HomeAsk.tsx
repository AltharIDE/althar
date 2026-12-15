import { useRef, useState } from 'react'

import { Composer } from '../../composer/Composer/Composer'
import { ModelPick } from '../../composer/ModelPick/ModelPick'
import { Pickers, PlacePick } from '../../composer/PlacePick/PlacePick'
import { Ideas } from '../../home/Ideas/Ideas'
import { TaskFace } from '../../thread/TaskFace/TaskFace'
import { Thread } from '../../thread/Thread/Thread'
import { Prose, Turn } from '../../thread/Turn/Turn'
import { You } from '../../thread/You/You'
import { MODEL_LIST, model, OPUS, useModelPrefs } from '../world/models'
import { PROJECT_LIST } from './home'
import { IDEAS_IN_A_PROJECT, IDEAS_ON_THIS_MAC } from './ideas'

/* The home's place to ask, as the window wires it: an idea over the composer, where it goes and who answers in its lower row. */

/** Who answers: the person's pins. */
export function ChatModel({ placement = 'below' }: { placement?: 'above' | 'below' }) {
  const [id, setId] = useState('claude-opus-5')
  const [effort, setEffort] = useState<string | null>(null)
  const prefs = useModelPrefs()
  const current = model(id)
  const def = prefs.defaultEffort(current)
  return (
    <ModelPick
      model={current}
      pinned={prefs.pinned}
      effort={effort ?? def}
      defaultEffort={def}
      owner="Chat"
      count={MODEL_LIST.length}
      placement={placement}
      onChange={(next) => {
        setId(next)
        setEffort(null)
      }}
      onEffort={setEffort}
    />
  )
}

/** The idea as it is put in the composer: a sentence of its own. */
const asAsked = (idea: string) => idea.charAt(0).toUpperCase() + idea.slice(1)

/**
 * Ideas over the composer: pressed, an idea goes in it; picking a project changes the pool, and the composer's words.
 * `computer` null is a home that isn't the person's own computer: no chat on no project, so it starts in a project.
 */
export function HomeAsk({ computer = 'This Mac', every, start = 0 }: { computer?: string | null; every?: number; start?: number }) {
  const [draft, setDraft] = useState('')
  const [place, setPlace] = useState<string | null>(computer === null ? (PROJECT_LIST[0]?.id ?? null) : null)
  const field = useRef<HTMLTextAreaElement>(null)
  const project = PROJECT_LIST.find((one) => one.id === place)
  return (
    <>
      <Ideas
        ideas={project === undefined ? IDEAS_ON_THIS_MAC : IDEAS_IN_A_PROJECT}
        resting={draft === ''}
        start={start}
        {...(every === undefined ? {} : { every })}
        onTake={(idea) => {
          setDraft(asAsked(idea))
          field.current?.focus()
        }}
      />
      <Composer
        value={draft}
        onChange={setDraft}
        onSubmit={() => setDraft('')}
        placeholder={project === undefined ? 'Ask anything' : `Ask anything in ${project.project.name}`}
        inputRef={field}
        picker={
          <Pickers>
            <PlacePick value={place} projects={PROJECT_LIST} {...(computer === null ? {} : { computer })} onChange={setPlace} />
            <ChatModel />
          </Pickers>
        }
      />
    </>
  )
}

/** A chat open, as the window draws one in the home's middle: its thread, and its composer under it. */
export function ChatOpen() {
  const [draft, setDraft] = useState('')
  return (
    <TaskFace
      composer={
        <Composer
          value={draft}
          onChange={setDraft}
          onSubmit={() => setDraft('')}
          placeholder="Ask Althar"
          picker={<ChatModel placement="above" />}
        />
      }
    >
      <Thread label="Why is my Mac slow">
        <You at="10:12">Why is my Mac slow since this morning?</You>
        <Turn model={OPUS} at="10:14">
          <Prose>
            Two things stand out. Spotlight is indexing a 140 GB folder of build output, and a Docker container left running since Friday
            holds 6 GB of memory. Stopping the container frees most of it at once; excluding the folder from Spotlight stops the indexing
            for good.
          </Prose>
          <Prose>Shall I stop the container and add the folder to Spotlight’s privacy list?</Prose>
        </Turn>
      </Thread>
    </TaskFace>
  )
}
