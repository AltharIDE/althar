import { around } from './around'
import { automations } from './automations'
import { board } from './board'
import { canvases } from './canvases'
import { finder } from './finder'
import { home } from './home'
import { ideas } from './ideas'
import { newProject } from './newProject'
import { news } from './news'
import { project } from './project'
import { reporting } from './report'
import { running } from './runs'
import { runsOn } from './runsOn'
import { start } from './start'
import { tabs } from './tabs'

/** Home, a project's board and what is around them. */
export const projects = {
  runsOn,
  ...home,
  ideas,
  ...board,
  ...project,
  ...newProject,
  ...start,
  ...tabs,
  ...finder,
  ...automations,
  ...canvases,
  ...running,
  ...news,
  ...reporting,
  ...around,
}
