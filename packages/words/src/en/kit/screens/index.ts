/* @althar/ui/screens: the whole screens, a file for each screen or the folder it is in. */

import { accountDoor, cloudAccountPanel, cloudBenefits, cloudBenefitsOffered, cloudBenefitsPictures, signInCode } from './accountDoor'
import { artifacts } from './artifacts'
import { automationPage, automations } from './automations'
import { comingNext, roadmapPicture } from './comingNext'
import { chatBar, home } from './home'
import { workspaceWelcome } from './workspaceWelcome'
import { newProject, projectRepositories } from './newProject'
import { apiVersionMismatch, dataNotMoved, openFailed, profileInUse } from './openings'
import { projectRules, whatAsks } from './projectRules'
import { welcome, welcomeDemo } from './welcome'
import { featureArt, releases, whatsNew, yourWorkers, yourWorkersPicture } from './whatsNew'
import { yourAccount } from './yourAccount'

export const screens = {
  accountDoor,
  cloudAccountPanel,
  cloudBenefits,
  cloudBenefitsOffered,
  cloudBenefitsPictures,
  signInCode,
  yourAccount,
  welcome,
  welcomeDemo,
  apiVersionMismatch,
  openFailed,
  profileInUse,
  dataNotMoved,
  home,
  chatBar,
  workspaceWelcome,
  newProject,
  projectRepositories,
  whatAsks,
  projectRules,
  automations,
  automationPage,
  artifacts,
  whatsNew,
  releases,
  featureArt,
  yourWorkers,
  yourWorkersPicture,
  comingNext,
  roadmapPicture,
}
