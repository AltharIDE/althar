import type { Scenario } from '../src/index'
import { accounts } from './accounts'
import { agentMerges } from './agentMerges'
import { answers } from './answers'
import { approvals } from './approvals'
import { askedReviews } from './askedReviews'
import { attention } from './attention'
import { cutActs } from './cutActs'
import { cutCalls } from './cutCalls'
import { cutHeard } from './cutHeard'
import { cutElsewhere } from './cutElsewhere'
import { cutLater } from './cutLater'
import { cutHalfWay } from './cutHalfWay'
import { commandLine } from './commandLine'
import { devices } from './devices'
import { drafts } from './drafts'
import { editors } from './editors'
import { ends } from './ends'
import { errands } from './errands'
import { finishing } from './finishing'
import { fullTasks } from './fullTasks'
import { handing } from './handing'
import { handedBack } from './handedBack'
import { holds } from './holds'
import { hosting } from './hosting'
import { asked } from './asked'
import { app } from './app'
import { appTools } from './appTools'
import { around } from './around'
import { asides } from './asides'
import { attaching } from './attaching'
import { canvases } from './canvases'
import { computerChats } from './chats'
import { cloud } from './cloud'
import { commands } from './commands'
import { conflicts } from './conflicts'
import { connections } from './connections'
import { coordinatorsLeads } from './coordinatorsLeads'
import { coordinatorsMoves } from './coordinatorsMoves'
import { automationEvents } from './automationEvents'
import { automationRuns } from './automationRuns'
import { automations } from './automations'
import { coordinatorsSettings } from './coordinatorsSettings'
import { coordinatorsTools } from './coordinatorsTools'
import { folders } from './folders'
import { integrations } from './integrations'
import { issues } from './issues'
import { issuesFollow } from './issuesFollow'
import { keeps } from './keeps'
import { leadPushes } from './leadPushes'
import { leads } from './leads'
import { made } from './made'
import { marks } from './marks'
import { openings } from './openings'
import { outside } from './outside'
import { meanwhile } from './meanwhile'
import { mergeLine } from './mergeLine'
import { missing } from './missing'
import { models } from './models'
import { plans } from './plans'
import { presets } from './presets'
import { projects } from './projects'
import { pullRequestActs } from './pullRequestActs'
import { pullRequestReads } from './pullRequestReads'
import { pullRequests } from './pullRequests'
import { pushes } from './pushes'
import { questions } from './questions'
import { resolving } from './resolving'
import { reads } from './reads'
import { recovering } from './recovering'
import { releaseActs } from './releaseActs'
import { releases } from './releases'
import { resuming } from './resuming'
import { reviewing } from './reviewing'
import { reviewsCut } from './reviewsCut'
import { shipReviews } from './shipReviews'
import { reviewsAfterMerge } from './reviewsAfterMerge'
import { reviewsOfOthers } from './reviewsOfOthers'
import { reviewsPutOn } from './reviewsPutOn'
import { reviewsRun } from './reviewsRun'
import { rounds } from './rounds'
import { rules } from './rules'
import { runs } from './runs'
import { setups } from './setups'
import { settings } from './settings'
import { shipping } from './shipping'
import { situations } from './situations'
import { stacks } from './stacks'
import { steps } from './steps'
import { stopping } from './stopping'
import { tasks } from './tasks'
import { taskParts } from './taskParts'
import { taskWork } from './taskWork'
import { teams } from './team'
import { terminals } from './terminals'
import { tools } from './tools'
import { turns } from './turns'
import { towards } from './towards'
import { elsewhere } from './elsewhere'
import { helpers } from './helpers'
import { waiting } from './waiting'
import { workerCrews } from './workerCrews'
import { workerMoves } from './workerMoves'
import { windows } from './windows'
import { workerCanvases } from './workerCanvases'
import { workerRuns } from './workerRuns'
import { workerTools } from './workerTools'
import { screenshots } from './screenshots'
import { onTheHost } from './onTheHost'
import { judging } from './judging'
import { workers } from './workers'
import { worktreeTools } from './worktreeTools'

/** Every scenario the runtimes are held to each other by, by what it is of. */
export const scenarios: ReadonlyArray<Scenario> = [
  ...reads,
  ...app,
  ...handedBack,
  ...canvases,
  ...editors,
  ...hosting,
  ...towards,
  ...elsewhere,
  ...helpers,
  ...settings,
  ...rules,
  ...folders,
  ...openings,
  ...made,
  ...projects,
  ...pullRequests,
  ...pullRequestActs,
  ...pullRequestReads,
  ...pushes,
  ...conflicts,
  ...resolving,
  ...attaching,
  ...around,
  ...shipping,
  ...drafts,
  ...errands,
  ...issues,
  ...issuesFollow,
  ...integrations,
  ...stacks,
  ...mergeLine,
  ...agentMerges,
  ...releases,
  ...releaseActs,
  ...leadPushes,
  ...marks,
  ...keeps,
  ...presets,
  ...accounts,
  ...models,
  ...connections,
  ...tools,
  ...cloud,
  ...commands,
  ...approvals,
  ...screenshots,
  ...onTheHost,
  ...judging,
  ...attention,
  ...devices,
  ...commandLine,
  ...workers,
  ...workerRuns,
  ...workerMoves,
  ...workerTools,
  ...workerCrews,
  ...workerCanvases,
  ...situations,
  ...waiting,
  ...plans,
  ...steps,
  ...answers,
  ...ends,
  ...holds,
  ...computerChats,
  ...finishing,
  ...reviewing,
  ...reviewsCut,
  ...askedReviews,
  ...cutActs,
  ...cutCalls,
  ...cutHeard,
  ...cutElsewhere,
  ...cutLater,
  ...cutHalfWay,
  ...shipReviews,
  ...handing,
  ...outside,
  ...stopping,
  ...resuming,
  ...recovering,
  ...rounds,
  ...teams,
  ...questions,
  ...turns,
  ...meanwhile,
  ...asides,
  ...missing,
  ...windows,
  ...leads,
  ...runs,
  ...setups,
  ...terminals,
  ...tasks,
  ...taskParts,
  ...taskWork,
  ...asked,
  ...coordinatorsTools,
  ...coordinatorsLeads,
  ...coordinatorsMoves,
  ...coordinatorsSettings,
  ...automations,
  ...automationEvents,
  ...automationRuns,
  ...fullTasks,
  ...reviewsAfterMerge,
  ...reviewsOfOthers,
  ...reviewsPutOn,
  ...reviewsRun,
  ...worktreeTools,
  ...appTools,
]
