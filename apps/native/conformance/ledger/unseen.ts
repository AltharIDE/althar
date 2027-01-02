/*
 * The kit's classes native names that neither a story nor a spec has drawn (`parity.json`'s `unreached`), sorted by why:
 *
 * - `elsewhere`: no Rust draws it by that name: a part of native's own (Select, Ask, Spinner, a painted scene) carries the
 *   look in its Rust, which reports no class.
 * - `unshown`: drawn by that name, of a component the app uses, in a state no story or spec shows. Each is owed a story,
 *   or a spec that reaches it. None is left.
 * - `dead`: the app never asks for it, in Electron or here: a story's alone, or a rule nothing uses (`hungMiddle`: the
 *   app hangs its sheet from the menu bar's mark, never from the middle).
 */

interface Unseen {
  readonly elsewhere?: string
  readonly unshown?: string
  readonly dead?: string
}

export const UNSEEN: Readonly<Record<string, Unseen>> = {
  'board/BoardCard/Chips.module.css': { elsewhere: 'file' },
  'board/WorkCard/WorkCard.module.css': { dead: 'agent' },
  'chrome/AttachPullRequest/AttachPullRequest.module.css': { elsewhere: 'field' },
  'chrome/BackCrumb/BackCrumb.module.css': { elsewhere: 'field' },
  'chrome/ChromeButton/ChromeButton.module.css': { elsewhere: 'said mark' },
  'chrome/LoadMeter/LoadPeek.module.css': { elsewhere: 'state' },
  'chrome/PlanGauge/PlanPeek.module.css': { elsewhere: 'heading action' },
  'chrome/ProjectHeader/ProjectHeader.module.css': { elsewhere: 'bar' },
  'chrome/ProjectSwitcher/ProjectSwitcher.module.css': { elsewhere: 'pop field' },
  'chrome/RunButton/RunButton.module.css': { elsewhere: 'button' },
  'chrome/RunPlace/RunPlace.module.css': { elsewhere: 'info' },
  'chrome/SignInEnds/SignInEnds.module.css': { elsewhere: 'dismiss' },
  'chrome/TaskParts/TaskParts.module.css': { elsewhere: 'form', dead: 'done' },
  'chrome/TaskWaits/TaskWaits.module.css': { elsewhere: 'pop' },
  'chrome/WorkStatus/WorkStatus.module.css': { elsewhere: 'preview' },
  'composer/Behind/Behind.module.css': { elsewhere: 'pop' },
  'composer/Comments/Comments.module.css': { elsewhere: 'facts' },
  'composer/DictationPill/DictationPill.module.css': { elsewhere: 'edit' },
  'composer/MergingPill/MergingPill.module.css': { elsewhere: 'contents' },
  'composer/Running/Running.module.css': { elsewhere: 'pop' },
  'coordinator/AutomationCard/AutomationCard.module.css': { elsewhere: 'field match value' },
  'files/Media/Media.module.css': { elsewhere: 'video audio' },
  'files/Pages/Pages.module.css': { elsewhere: 'picture' },
  'outputs/ChangeView/ChangeView.module.css': { elsewhere: 'dir' },
  'primitives/Ask/Ask.module.css': { elsewhere: 'card quiet head kicker who what foot answered said wrap undo detail' },
  'primitives/Field/Field.module.css': { elsewhere: 'invalid error' },
  'primitives/FileChanges/FileChanges.module.css': { elsewhere: 'files file path dir none' },
  'primitives/Kbd/Kbd.module.css': { elsewhere: 'kbd' },
  'primitives/LiveDot/LiveDot.module.css': { elsewhere: 'dot signal ping urgent pulse' },
  'primitives/MergeButton/MergeButton.module.css': { elsewhere: 'small dot pressed room check ring' },
  'primitives/Model/Model.module.css': { elsewhere: 'mark' },
  'primitives/Segmented/Segmented.module.css': { elsewhere: 'kbd' },
  'primitives/Select/Select.module.css': { elsewhere: 'content item check find options none' },
  'primitives/SidePanel/SidePanel.module.css': { elsewhere: 'back title body' },
  'primitives/Skeleton/Skeleton.module.css': { elsewhere: 'skeleton line block sheet' },
  'primitives/Spinner/Spinner.module.css': { elsewhere: 'spin small large' },
  'screens/NewProject/NewProject.module.css': { dead: 'empty hostedMark' },
  'screens/ProjectRules/ProjectRules.module.css': { elsewhere: 'yours', dead: 'keyOnly' },
  'screens/Welcome/Station.module.css': { elsewhere: 'box text' },
  'screens/WhatsNew/YourWorkers.module.css': {
    elsewhere:
      'scene fade node spoke card glow wire ping machine box light travel term prompt name state rule log screen said branch status live',
  },
  'setup/AboutAlthar/AboutAlthar.module.css': { elsewhere: 'mark' },
  'setup/OtherTools/OtherTools.module.css': { elsewhere: 'was' },
  'setup/OwnSetup/OwnSetup.module.css': { elsewhere: 'name' },
  'setup/Phones/PhoneList.module.css': { elsewhere: 'danger' },
  'setup/Preferences/Preferences.module.css': { dead: 'hungMiddle' },
  'setup/Relay/RelayWire.module.css': { elsewhere: 'comet' },
  'setup/RepositoryMap/RepositoryMap.module.css': { elsewhere: 'fresh' },
  'setup/ReviewSeal/ReviewSeal.module.css': { elsewhere: 'caret pick' },
  'setup/Runtimes/Runtimes.module.css': { elsewhere: 'add' },
  'setup/SetupWalk/SetupWalk.module.css': { elsewhere: 'comet' },
  'setup/TaskFolderPlace/TaskFolderPlace.module.css': { elsewhere: 'problem' },
  'thread/Asides/Asides.module.css': { elsewhere: 'pop' },
  'thread/Code/Code.module.css': { elsewhere: 'peek' },
  'thread/CodeBlock/CodeBlock.module.css': { elsewhere: 'dir' },
  'thread/Document/Document.module.css': { elsewhere: 'rest restInner' },
  'thread/Markdown/Markdown.module.css': { elsewhere: 'fresh' },
  'thread/PushRequest/PushRequest.module.css': { elsewhere: 'blocked' },
  'thread/Question/Question.module.css': { elsewhere: 'words' },
  'thread/Review/Review.module.css': { elsewhere: 'model' },
  'thread/StepGraph/StepGraph.module.css': { elsewhere: 'edge' },
  'thread/Table/Table.module.css': { elsewhere: 'caption' },
  'thread/TablePanel/TablePanel.module.css': { elsewhere: 'table' },
  'thread/ThreadNavigator/ThreadNavigator.module.css': { elsewhere: 'preview' },
}
