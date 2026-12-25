/*
 * The classes of Electron's style modules that no Rust names, each with how the native app draws what they are for
 * (`parity.ts`). A part of the kit is `STORIES`: its look is written in its own Rust, and its stories, drawn in both apps,
 * are compared picture by picture, so what is missing of it would show there. One of the window's says where it is.
 */

const STORIES = 'its stories, compared'

export const DRAWN: Readonly<Record<string, { readonly classes: string; readonly how: string }>> = {
  'board/BoardCard/Chips.module.css': {
    classes: 'folder file',
    how: STORIES,
  },
  'chrome/LoadMeter/LoadPeek.module.css': {
    classes:
      'sparkLine sparkStart sparkOurs rowsHead footWords footTitle footNote troubled markLine meterName meterTrack meterFill meterHigh',
    how: STORIES,
  },
  'chrome/PlanGauge/PlanPeek.module.css': {
    classes: 'cardProblem',
    how: STORIES,
  },
  'chrome/RunButton/RunButton.module.css': {
    classes: 'hollow',
    how: STORIES,
  },
  'chrome/TaskParts/TaskParts.module.css': {
    classes: 'facts',
    how: STORIES,
  },
  'composer/ContextRing/ContextRing.module.css': {
    classes: 'track fill',
    how: STORIES,
  },
  'coordinator/AutomationCard/AutomationCard.module.css': {
    classes: 'area pattern',
    how: STORIES,
  },
  'coordinator/PresetOffer/PresetOffer.module.css': {
    classes: 'info',
    how: STORIES,
  },
  'dock/Dock/Dock.module.css': {
    classes: 'dock',
    how: STORIES,
  },
  'files/Pages/Pages.module.css': {
    classes: 'undrawn',
    how: STORIES,
  },
  'files/Sheet/Sheet.module.css': {
    classes: 'space cells trouble',
    how: STORIES,
  },
  'foundations/HalftoneMark/HalftoneMark.module.css': {
    classes: 'mark',
    how: STORIES,
  },
  'foundations/Light/Light.module.css': {
    classes: 'light column grain',
    how: STORIES,
  },
  'foundations/Logo/Logo.module.css': {
    classes: 'logo point',
    how: STORIES,
  },
  'foundations/Marks/Marks.module.css': {
    classes: 'mark chip',
    how: STORIES,
  },
  'foundations/ProjectMark/ProjectMark.module.css': {
    classes:
      'mark tile clay ochre sand olive moss teal slate indigo plum rose brick umber ground ink deep paper edge quiet run track arc you',
    how: STORIES,
  },
  'primitives/Ask/Ask.module.css': {
    classes: 'flow noteCode',
    how: STORIES,
  },
  'primitives/BranchSelect/BranchSelect.module.css': {
    classes: 'trigger quiet filled button value chev list find options item name hint check create verb none note',
    how: STORIES,
  },
  'primitives/Checks/Checks.module.css': {
    classes: 'checks check mark you main name by added detail',
    how: STORIES,
  },
  'primitives/Dialog/Dialog.module.css': {
    classes: 'overlay dialog tall actions head back title description body',
    how: STORIES,
  },
  'primitives/Field/Field.module.css': {
    classes: 'large area',
    how: STORIES,
  },
  'primitives/FileChanges/FileChanges.module.css': {
    classes: 'bar stat statAdd statDel',
    how: STORIES,
  },
  'primitives/Fold/Fold.module.css': {
    classes: 'caretOpen',
    how: STORIES,
  },
  'primitives/FormRow/FormRow.module.css': {
    classes: 'row label title note control',
    how: STORIES,
  },
  'primitives/HoverCard/HoverCard.module.css': {
    classes: 'card tip',
    how: STORIES,
  },
  'primitives/IconButton/IconButton.module.css': {
    classes: 'ringTrack ringFill',
    how: STORIES,
  },
  'primitives/Kbd/Kbd.module.css': {
    classes: 'onFill',
    how: STORIES,
  },
  'primitives/Menu/Menu.module.css': {
    classes:
      'menu group heading separator item description lead label hint check tall text note danger said quietDanger setting settingLabel segments segment switchRow switchText switchNote switch held',
    how: STORIES,
  },
  'primitives/MergeButton/MergeButton.module.css': {
    classes: 'standing pressedSmall onSignal onPaper',
    how: STORIES,
  },
  'primitives/MergeFeel/MergeFeel.module.css': {
    classes: 'layer ghost dot ring spark',
    how: STORIES,
  },
  'primitives/NoteForm/NoteForm.module.css': {
    classes: 'form entry actions',
    how: STORIES,
  },
  'primitives/Panel/Panel.module.css': {
    classes: 'panel head kicker title lede foot',
    how: STORIES,
  },
  'primitives/Popover/Popover.module.css': {
    classes: 'panel padded',
    how: STORIES,
  },
  'primitives/Segmented/Segmented.module.css': {
    classes: 'dotStill',
    how: STORIES,
  },
  'primitives/Select/Select.module.css': {
    classes: 'searchable',
    how: STORIES,
  },
  'primitives/Spinner/Spinner.module.css': {
    classes: 'onFill',
    how: STORIES,
  },
  'primitives/TaskGlyph/TaskGlyph.module.css': {
    classes: 'live you icon',
    how: STORIES,
  },
  'renderer/features/board/Board.module.css': {
    classes: 'chips heldLink',
    how: 'A plain row round the chips, laid out where they are drawn, and the link’s margins, on the kit’s LinkButton (features/board/view.rs).',
  },
  'renderer/features/canvases/ArtifactRoom.module.css': {
    classes: 'dragging',
    how: 'A sheet over the page while an edge is dragged, so a frame under it doesn’t take the pointer: native’s drags hold the pointer themselves.',
  },
  'renderer/features/connections/Connections.module.css': {
    classes: 'sideBody',
    how: 'The side panel’s padding, on the kit’s SidePanelBody (features/connections/panel_view.rs).',
  },
  'renderer/features/edge/Edge.module.css': {
    classes: 'menu',
    how: 'The page of the edge’s own window: native’s sheet is a window sized to what it draws (app/src/edge.rs).',
  },
  'renderer/features/finder/one.module.css': {
    classes: 'glide quoted',
    how: 'The highlight that slides (features/finder/morph.rs, glide) and quoted words, which are a run of the line’s text (Piece::Quoted).',
  },
  'renderer/features/finder/search.module.css': {
    classes: 'overlay labelCount labelMore hit',
    how: 'The dialog’s own layer, two parts of a label no caller gives, and the letters found, which are runs of the line’s text (features/finder/view.rs).',
  },
  'renderer/features/newProject/NewProject.module.css': {
    classes: 'olderLine',
    how: 'The line over a workspace’s update, which the update’s own card says (features/new_project/view.rs, asks_to_update).',
  },
  'renderer/features/project/Asides.module.css': {
    classes: 'ghost',
    how: 'The copy that flies to the board, drawn by features/board/landing.rs.',
  },
  'renderer/features/project/TaskAskOf.module.css': {
    classes: 'failure',
    how: 'A margin over why an answer didn’t go, set where the ask is drawn (shared/thread/cards_view.rs).',
  },
  'renderer/features/repositories/Repositories.module.css': {
    classes: 'error',
    how: 'It takes a margin off that native’s Problem doesn’t have.',
  },
  'renderer/features/rules/SandboxList.module.css': {
    classes: 'adderKey',
    how: 'The ↵ after where a command goes, the kit’s Kbd (features/rules/sandbox_list.rs).',
  },
  'renderer/features/settings/agents/ToolSections.module.css': {
    classes: 'failedLoad root',
    how: 'A box round the section with no look of its own, and a margin over why it couldn’t be read (features/settings/tools_view.rs).',
  },
  'renderer/features/tabs/Tabs.module.css': {
    classes: 'frame screen',
    how: 'The window’s own column, the bar over the screen (views/window.rs).',
  },
  'renderer/features/task/Task.module.css': {
    classes: 'external',
    how: 'The link to an earlier pull request on its host, which is the kit’s LinkButton (features/task/outputs_view.rs).',
  },
  'renderer/features/task/thread/FastLaneOf.module.css': {
    classes: 'failure',
    how: 'A margin over why an answer didn’t go, set where the small change is drawn (features/task/small_change_view.rs).',
  },
  'renderer/features/workspaces/ManageWorkspaces.module.css': {
    classes: 'keyAction',
    how: 'Try again beside why a key wasn’t set up, on the kit’s LinkButton (features/workspaces/manage_view.rs).',
  },
  'renderer/shared/cards/Holders.module.css': {
    classes: 'front',
    how: 'Dead in Electron’s card, which is never given the way to the front of the line; the task’s own is on the chip over its composer in both.',
  },
  'renderer/shared/thread/EarlierTurns.module.css': {
    classes: 'sentinel',
    how: 'It only keeps an empty node out of the layout; native draws no node there (shared/thread/view.rs, earlier_turns).',
  },
  'screens/Artifacts/Artifacts.module.css': {
    classes: 'ink1 ink2 ink3 stroke',
    how: STORIES,
  },
  'screens/Launch/Launch.module.css': {
    classes: 'launch behind veil through paper light column grain mark',
    how: STORIES,
  },
  'screens/Welcome/Scenes.module.css': {
    classes: 'links still',
    how: STORIES,
  },
  'screens/Welcome/Station.module.css': {
    classes: 'instant sketch',
    how: STORIES,
  },
  'screens/WhatsNew/YourWorkers.module.css': {
    classes:
      'doing world orbit ticks packet pill pillText termLight dollar lid menuBar menuApp menuItems notch camera hinge baseLit thumb task saidText ok del count countLabel',
    how: STORIES,
  },
  'screens/WorkspaceWelcome/WorkspaceWelcome.module.css': {
    classes: 'fanCard byHandFold',
    how: STORIES,
  },
  'screens/YourAccount/YourAccount.module.css': {
    classes: 'prefixed',
    how: STORIES,
  },
  'setup/Computers/Computers.module.css': {
    classes: 'runMore',
    how: STORIES,
  },
  'setup/OwnSetup/OwnSetup.module.css': {
    classes: 'dir',
    how: STORIES,
  },
  'setup/Phones/PairPhone.module.css': {
    classes: 'point halo',
    how: STORIES,
  },
  'setup/RepositoryMap/RepositoryMap.module.css': {
    classes: 'wireEnd dashed',
    how: STORIES,
  },
  'thread/Canvas/Canvas.module.css': {
    classes: 'write boardDownload boardDownloadFailed',
    how: STORIES,
  },
  'thread/Code/Code.module.css': {
    classes: 'pathName choiceFolder',
    how: STORIES,
  },
  'thread/Permission/Permission.module.css': {
    classes: 'legend',
    how: STORIES,
  },
  'thread/StepGraph/StepGraph.module.css': {
    classes: 'edgeDone headDone edgeRound edgeNext headRound headNext edgeLive headLive edgeYou headYou ghost',
    how: STORIES,
  },
  'thread/TablePanel/TablePanel.module.css': {
    classes: 'tableBody',
    how: STORIES,
  },
  'thread/Tool/Tool.module.css': {
    classes: 'cancelled',
    how: STORIES,
  },
  'thread/UndoTurn/UndoTurnDialog.module.css': {
    classes: 'confirm',
    how: STORIES,
  },
}
