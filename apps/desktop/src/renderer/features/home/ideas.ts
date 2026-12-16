import { words } from '@althar/words'
import { device, platform } from '../../shared/words/device'

/*
 * Ideas of what to ask on the home, over its composer: each the end of "Ask Althar to …" (the kit's Ideas), from the pool
 * of the place picked for what is asked. With no project, this computer itself, its files, a bit of code, something to
 * learn, write or sort out; in a project, its code, its tests, its build, its issues and pull requests.
 */

/** With a project: its code, its tests, its build, its issues and pull requests. */
export const IN_A_PROJECT: readonly string[] = words.app.projects.ideas.inAProject

/** The ideas with no project, for the system Althar runs on, said of this computer as it names it. */
export const ON_THIS_COMPUTER: readonly string[] = words.app.projects.ideas.onThisComputer(platform, device.this)

/** The idea as it is put in the composer: a sentence of its own. */
export const asAsked = (idea: string) => idea.charAt(0).toUpperCase() + idea.slice(1)
