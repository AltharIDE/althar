import type { ReactNode } from 'react'

import { ProjectMark } from '../../foundations/ProjectMark/ProjectMark'
import type { ProjectInk } from '../../foundations/ProjectMark/drawing'
import { Button } from '../../primitives/Button/Button'
import { Code } from '../../primitives/Code/Code'
import { Dialog } from '../../primitives/Dialog/Dialog'
import s from './LinkRefused.module.css'

/*
 * A link that opens Althar (althar://new, a project with a task drafted, or
 * althar://task, a task) that the window can't follow as it is: it names a
 * project Althar doesn't have, it names several, it says no project or too
 * much, its task starts with a command, it names a task Althar hasn't (with
 * its project's board instead, where the project is there), it isn't a link to
 * a task Althar can read, or Althar couldn't look. Said over the window, with the way
 * on where there is one: New project, the project the person means, or Try
 * again, the dialog staying up while Althar looks. Nothing in the link is
 * drafted until it has its project.
 */

/** A project a link names, as the person knows it. */
export interface LinkProject {
  readonly id: string
  readonly name: string
  readonly seed: string
  readonly ink: ProjectInk
}

/** Why a link wasn't followed: what it names, where that matters to the person. */
export type LinkRefusal =
  | { readonly kind: 'unknown'; readonly project: string }
  | { readonly kind: 'several'; readonly project: string; readonly projects: ReadonlyArray<LinkProject> }
  | { readonly kind: 'no-project' }
  | { readonly kind: 'too-long'; readonly most: number }
  | { readonly kind: 'command' }
  /**
   * A task Althar has on no home it's connected to; its project's board is the way on where the project is here. `unreached`
   * where a home couldn't be looked on, so the task may be there: Try again looks again, `looking` while it does.
   */
  | { readonly kind: 'task-gone'; readonly board: LinkProject | null; readonly unreached?: boolean; readonly looking?: boolean }
  /** A link to a task that holds more than its task and project, or less, or is too long. */
  | { readonly kind: 'task-unread' }
  /** `looking` while Althar looks again, as Try again asked. */
  | { readonly kind: 'failed'; readonly why: string; readonly looking?: boolean }

export interface LinkRefusedText {
  unknown: string
  /** How a link to what it names can be followed: by adding it, then opening the link again. */
  unknownWhat: (project: ReactNode) => ReactNode
  several: string
  severalWhat: (project: ReactNode) => ReactNode
  unread: string
  noProject: string
  /** A link longer than it may be: its task, mostly, and, rarely, its project or the whole link. */
  tooLong: (most: number) => string
  command: string
  /** A task the link names that Althar doesn't have: deleted, or on a home this computer isn't connected to. */
  taskGone: string
  taskGoneWhat: string
  /** A home Althar is connected to couldn't be looked on, so the task may be on it. */
  taskGoneUnreached: string
  taskUnreadWhat: string
  board: string
  close: string
  newProject: string
  tryAgain: string
}

export const linkRefusedText: LinkRefusedText = {
  unknown: 'This project isn’t in Althar',
  unknownWhat: (project) => <>Add {project} as a project, then open the link again.</>,
  several: 'Which project is it for?',
  severalWhat: (project) => <>{project} is in more than one project.</>,
  unread: 'This link can’t be opened',
  noProject: 'It doesn’t say which project the task is for.',
  tooLong: (most) =>
    `It’s longer than a link can be: a task may be at most ${most.toLocaleString('en-US')} characters. Copy the text into the project’s composer instead.`,
  command: 'Its task starts with a command, which a link can’t give. Copy the text into the project’s composer instead.',
  taskGone: 'This task isn’t in Althar',
  taskGoneWhat: 'It may have been deleted, or it may be on a computer this one isn’t connected to.',
  taskGoneUnreached: 'Althar couldn’t look on every computer it’s connected to, so the task may be on one of them.',
  taskUnreadWhat: 'A link to a task holds its task and its project, and nothing else.',
  board: 'Open the board',
  close: 'Close',
  newProject: 'New project',
  tryAgain: 'Try again',
}

export interface LinkRefusedProps {
  refusal: LinkRefusal
  onClose: () => void
  /** New project, for a link to one Althar doesn't have; left out where none can be made from here. */
  onNewProject?: () => void
  /** One of the projects a link names: its task is drafted there. */
  onProject: (projectId: string) => void
  /** Looking for its project again, where Althar couldn't. */
  onTryAgain: () => void
  /** The board of the project a link to a task names, where the task isn't found and the project is here. */
  onBoard?: (projectId: string) => void
  text?: Partial<LinkRefusedText>
}

export function LinkRefused({ refusal, onClose, onNewProject, onProject, onTryAgain, onBoard, text }: LinkRefusedProps) {
  const t = { ...linkRefusedText, ...text }
  const close = (
    <Button variant="quiet" onClick={onClose}>
      {t.close}
    </Button>
  )
  switch (refusal.kind) {
    case 'unknown':
      return (
        <Dialog
          title={t.unknown}
          description={t.unknownWhat(<Code>{refusal.project}</Code>)}
          onClose={onClose}
          width={440}
          actions={
            <>
              {close}
              {onNewProject !== undefined && <Button onClick={onNewProject}>{t.newProject}</Button>}
            </>
          }
        />
      )
    case 'several':
      return (
        <Dialog title={t.several} description={t.severalWhat(<Code>{refusal.project}</Code>)} onClose={onClose} width={440} actions={close}>
          <ul className={s.projects}>
            {refusal.projects.map((project) => (
              <li key={project.id}>
                <button type="button" className={s.project} onClick={() => onProject(project.id)}>
                  <ProjectMark seed={project.seed} ink={project.ink} size={15} />
                  <span className={s.name}>{project.name}</span>
                </button>
              </li>
            ))}
          </ul>
        </Dialog>
      )
    case 'task-gone':
      return (
        <Dialog
          title={t.taskGone}
          description={refusal.unreached === true ? t.taskGoneUnreached : t.taskGoneWhat}
          onClose={onClose}
          width={440}
          actions={
            <>
              {close}
              {refusal.unreached === true && (
                <Button variant="quiet" onClick={onTryAgain} busy={refusal.looking}>
                  {t.tryAgain}
                </Button>
              )}
              {refusal.board !== null && onBoard !== undefined && <Button onClick={() => onBoard(refusal.board!.id)}>{t.board}</Button>}
            </>
          }
        />
      )
    case 'task-unread':
      return <Dialog title={t.unread} description={t.taskUnreadWhat} onClose={onClose} width={440} actions={close} />
    case 'failed':
      return (
        <Dialog
          title={t.unread}
          description={refusal.why}
          onClose={onClose}
          width={440}
          actions={
            <>
              {close}
              <Button onClick={onTryAgain} busy={refusal.looking}>
                {t.tryAgain}
              </Button>
            </>
          }
        />
      )
    default:
      return (
        <Dialog
          title={t.unread}
          description={refusal.kind === 'no-project' ? t.noProject : refusal.kind === 'command' ? t.command : t.tooLong(refusal.most)}
          onClose={onClose}
          width={440}
          actions={close}
        />
      )
  }
}
