import { type ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import { inOrder } from '../../lib/dom/inOrder'
import { ProjectMark } from '../../foundations/ProjectMark/ProjectMark'
import type { ProjectInk } from '../../foundations/ProjectMark/drawing'
import { Button } from '../../primitives/Button/Button'
import { Code } from '../../primitives/Code/Code'
import { Dialog } from '../../primitives/Dialog/Dialog'
import s from './LinkRefused.module.css'

/*
 * A link that opens Althar on a project with a task drafted (althar://new)
 * that the window can't follow as it is: it names a project Althar doesn't
 * have, it names several, it says no project or too much, its task starts
 * with a command, or Althar couldn't look. Said over the window, with the way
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
  /** `looking` while Althar looks again, as Try again asked. */
  | { readonly kind: 'failed'; readonly why: string; readonly looking?: boolean }

export type LinkRefusedText = Omit<Words['kit']['chrome']['linkRefused'], 'unknownWhat' | 'severalWhat'> & {
  /** How a link to what it names can be followed: by adding it, then opening the link again. */
  unknownWhat: (project: ReactNode) => ReactNode
  severalWhat: (project: ReactNode) => ReactNode
}

export const linkRefusedText: LinkRefusedText = {
  ...words.kit.chrome.linkRefused,
  unknownWhat: (project) => inOrder(words.kit.chrome.linkRefused.unknownWhat(project)),
  severalWhat: (project) => inOrder(words.kit.chrome.linkRefused.severalWhat(project)),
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
  text?: Partial<LinkRefusedText>
}

export function LinkRefused({ refusal, onClose, onNewProject, onProject, onTryAgain, text }: LinkRefusedProps) {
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
