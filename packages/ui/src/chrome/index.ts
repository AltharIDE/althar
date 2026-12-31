/*
 * The window's own furniture, @althar/ui/chrome: the tabs, the title bar, a
 * project's and a task's head, the meters, and the questions they ask first.
 * A terminal is an entry of its own, @althar/ui/terminal.
 */

export * from './BackCrumb/BackCrumb'
export * from './ChromeButton/ChromeButton'
export * from './Finder/Finder'
export { SearchDialog } from './Finder/SearchDialog'
export * from './ProjectSwitcher/ProjectSwitcher'
export * from './ProjectTabs/ProjectTabs'
export * from './PaneLayout/PaneLayout'
export * from './RoomSwitch/RoomSwitch'
export * from './TaskHeader/TaskHeader'
export * from './TaskParts/TaskParts'
export * from './TaskParts/WorktreeBody'
export * from './ReachLine/ReachLine'
export * from './TaskMenu/TaskMenu'
export * from './TaskMenu/MoveTask'
export * from './ProjectHeader/ProjectHeader'
export * from './RunButton/RunButton'
export * from './RunPlace/RunPlace'
export * from './StatusLine/StatusLine'
export * from './RemoveProject/RemoveProject'
export * from './LinkRefused/LinkRefused'
export * from './AbandonTask/AbandonTask'
export * from './QuitWork/QuitWork'
export * from './AttachPullRequest/AttachPullRequest'
export * from './ReportProblem/ReportProblem'
export * from './TitleBar/TitleBar'
export * from './WindowButtons/WindowButtons'
export * from './WorkStatus/WorkStatus'
export * from './Offline/Offline'
export * from './UpdateReady/UpdateReady'
export * from './SignInEnds/SignInEnds'
export * from './Updates/Updates'
export * from './PlanGauge/PlanGauge'
export * from './PlanGauge/PlanPeek'
export { type PlanAccount, type PlanAgent, type PlanWindow, UsageTone, usageTone } from './PlanGauge/plan'
export * from './LoadMeter/LoadMeter'
export * from './LoadMeter/LoadPeek'
export {
  type AgentsWhy,
  fewerOf,
  freesUpWords,
  heldBackWords,
  type LoadAgents,
  type LoadGlance,
  type LoadPoint,
  type LoadRow,
  type LoadWorker,
  type WorkerState,
} from './LoadMeter/load'
export * from './TaskWaits/TaskWaits'
export * from './Said/Said'
