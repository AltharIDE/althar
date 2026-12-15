import { useNavigate } from '@tanstack/react-router'
import { useCallback, useEffect, useState } from 'react'

import { BackCrumb, TaskHeader, TitleBar } from '@althar/ui/chrome'
import { Icon, TaskStatus } from '@althar/ui/foundations'
import { Button } from '@althar/ui/primitives'

import { useVisit } from '../../../src/renderer/features/tabs/TabsFrame'
import { TaskAside } from '../../../src/renderer/features/task/TaskAside'
import { KILN, leadThread, TASK_THREAD } from '../data'
import { Design } from '../Design'
import { isTyping } from '../keys'
import { FACTS } from '../said'
import { lab, makerOf, SIDES, type Side, useLab } from '../state'
import { pageOf } from '../takes'
import { said, Who } from '../Who'
import c from './TwoLeads.module.css'

/*
 * C: the arena is one task with two leads, each building the real page on a
 * branch of its own. The task's screen holds both: their conversations side
 * by side while they work, their running pages once they are done. Choosing
 * one makes the task an ordinary one, on that branch; the other lead becomes
 * its reviewer.
 */

type Face = 'thread' | 'page'

export function TwoLeads() {
  const s = useLab()
  const navigate = useNavigate()
  useVisit(TASK_THREAD, KILN)
  const done = s.m >= 2
  // Both done, their pages are what there is to look at, until the person asks for their threads.
  const [asked, setAsked] = useState<{ readonly face: Face; readonly done: boolean } | null>(null)
  const face: Face = asked !== null && asked.done === done ? asked.face : done ? 'page' : 'thread'
  const setFace = useCallback((to: Face) => setAsked({ face: to, done }), [done])
  const back = () => void navigate({ to: '/projects/$projectId', params: { projectId: KILN }, search: {} })
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (isTyping(event)) return
      if (event.key === 't') setFace('thread')
      if (event.key === 'p') setFace('page')
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [setFace])
  return (
    <div className={c.screen}>
      <TitleBar
        lights="none"
        end={
          <TaskHeader<Face>
            title="A page to give a class to a friend"
            status={done ? TaskStatus.Yours : TaskStatus.Running}
            state={done ? 'Choose one' : '2 leads at work'}
            faces={[
              { value: 'thread', label: 'Threads', kbd: 'T' },
              { value: 'page', label: 'Pages', kbd: 'P' },
            ]}
            face={face}
            onFace={setFace}
          />
        }
      >
        <BackCrumb to="kiln" onBack={back} title="A page to give a class to a friend" />
      </TitleBar>
      <div className={c.leads}>
        {SIDES.map((side) => (
          <Lead key={side} side={side} face={face} onBack={back} />
        ))}
      </div>
    </div>
  )
}

function Lead({ side, face, onBack }: { side: Side; face: Face; onBack: () => void }) {
  const s = useLab()
  const maker = makerOf(s, side)
  const done = s.m >= 2
  return (
    <section className={c.lead} aria-label={said(s, side)}>
      <header className={c.head}>
        <Who s={s} side={side} strong />
        <span className={c.branch}>
          <Icon name="branch" size={12} /> {maker === 'opus' ? 'gift-a-class' : 'gift-a-class-2'}
        </span>
        <span className={c.grow} />
        {done && (
          <>
            <span className={c.facts}>
              {FACTS[maker].took} · +{FACTS[maker].added}
            </span>
            <Button size="small" variant="signal" onClick={() => lab.choose(side)}>
              Choose {said(s, side)}
            </Button>
          </>
        )}
      </header>
      <div className={c.body} data-face={face}>
        {face === 'thread' ? (
          <TaskAside threadId={leadThread(maker)} onBack={onBack} own />
        ) : done ? (
          <Design src={pageOf(maker, 1)} title={said(s, side)} scroll="leads" />
        ) : (
          <p className={c.none}>Nothing runs yet</p>
        )}
      </div>
    </section>
  )
}
