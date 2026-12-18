import { describe, expect, it } from 'vitest'

/*
 * Buttons come from the primitives: Button, ActionButton, SplitButton,
 * IconButton, LinkButton, CopyButton, and ChromeButton in the chrome. A
 * plain <button> outside them is either one of the kinds below, listed with
 * its reason, or a primitive drawn again by hand, which then drifts from the
 * original by a pixel or a shade. A new file with a plain button fails here
 * until it is moved onto a primitive or listed with why it can't be.
 */
const PLAIN: Readonly<Record<string, string>> = {
  /* the whole card or row is the target */
  'board/Board/CardTitle.tsx': 'a card’s or row’s title, stretched over it',
  'board/Board/Board.tsx': 'a collapsed lane’s rail, the whole of which opens it',
  'dock/ListPeek/ListPeek.tsx': 'an entry of the list',
  'screens/WorkspaceWelcome/WorkspaceWelcome.tsx': 'a way in, a card with its picture, the whole of which starts it',
  'screens/AccountDoor/AccountDoor.tsx': 'a way in at the door, a tile with its mark and words, the whole of which takes it',
  'screens/YourAccount/AccountCard.tsx': 'who the person is, a card with their picture and words, the whole of which opens their account',
  'screens/YourAccount/PictureEdit.tsx': 'the person’s picture itself, round, which a file is chosen by or dropped on',
  'outputs/ChangeSet/ChangeSet.tsx': 'the line of its checks, which folds their list; a folder’s row, which folds its files',
  'outputs/ChangeSet/MergeNeeds.tsx':
    'the line of its checks among its needs, which folds their list; its met needs’ line, which folds them',
  'outputs/WhatItMade/WhatItMade.tsx': 'a picture, which opens full size',
  'thread/External/External.tsx': 'the row of an external call',
  'thread/NoteDetails/NoteDetails.tsx': 'the Details row of a note, which folds the raw answer under it',
  'thread/FileArtifact/FileArtifact.tsx': 'the preview, which opens the file',
  'thread/Canvas/ArtifactPicture.tsx': 'an artifact’s picture, which opens it; folded, its title and version in a line, which do the same',
  'thread/Markdown/Markdown.tsx': 'a link in a document to a file, set in its prose as a link, which opens that file',
  'thread/StartedTask/StartedTask.tsx': 'a started task’s chip, the whole of which opens that task',
  'home/OtherWorkspaces/OtherWorkspaces.tsx':
    'another workspace’s chip on Home, its glyph, name and violet count, the whole of which goes there',
  'thread/Canvas/CanvasLine.tsx': 'a canvas’s title and version in its line, which opens it beside the conversation',
  'thread/Canvas/CanvasChip.tsx': 'a canvas’s chip, its mark and title, the whole of which opens it',
  'screens/Artifacts/Artifacts.tsx': 'an artifact’s row, the whole of which opens it',
  'chrome/ProjectSwitcher/ProjectSwitcher.tsx': 'the switcher’s trigger and its project rows',
  'chrome/LinkRefused/LinkRefused.tsx': 'a project’s row, its mark and name, the whole of which drafts the link’s task there',
  'home/SinceRow/SinceRow.tsx': 'what happened, stretched over its row',
  'home/NeedLine/NeedLine.tsx': 'the call’s title, which opens its task',
  'setup/OtherTools/OtherTools.tsx': 'a tool’s tile, the whole of which takes all it left, and its corner, which opens it',
  'home/ProjectList/ProjectList.tsx': 'a project’s row, which opens it; the quiet line, which folds',
  'chrome/ProjectTabs/ProjectTabs.tsx': 'a tab, whose shape joins the bar below it',
  'chrome/StatusLine/StatusLine.tsx': 'an item of the status line, words in a row, and its X in its mark’s place',
  'chrome/TerminalView/TerminalView.tsx': 'find’s match-case, whole-word and regex toggles, glyphs in a row as an editor’s are',
  'setup/SetupTimeline/SetupTimeline.tsx':
    'a line of a setup, its words, pressed to change them in place; a step’s foot, a line of the list, that adds another',
  'board/NextLine/NextLine.tsx': 'a row’s grip in the lane’s margin, held to drag the row',
  'chrome/WindowButtons/WindowButtons.tsx': 'the traffic lights, whose shape is the system’s own',
  'chrome/WorkStatus/WorkStatus.tsx': 'a row of what needs you, in the count’s preview; the bare count, the words of the chip it sits in',
  'chrome/LoadMeter/LoadPeek.tsx': 'a piece of work’s row, which opens it',
  'composer/Comments/Comments.tsx': 'a comment’s chip, the whole of which opens it again on the page',
  'thread/StepGraph/StepGraph.tsx': 'a step’s card, the whole of which opens its report; a round’s marker, a pill over the lanes',
  'screens/Automations/Automations.tsx': 'an automation’s name, stretched over its card, which opens its page',
  'screens/Automations/AutomationPage.tsx': 'a run’s row, which opens its task',
  'setup/TaskFolderPlace/TaskFolderPlace.tsx':
    'the place at the row’s end, its crumbs as a file manager says them, quiet till the pointer comes, which opens its menu',
  'setup/TaskFolders/TaskFolders.tsx':
    'the disk’s legend, the whole of which opens the list of folders; a folder’s row, which opens its task',
  'thread/Reviewer/Reviewer.tsx': 'a finding’s row, which opens it under its line in the code',
  'thread/Reviewer/FindingNote.tsx': 'a finding’s title, which opens it under its line in the code',
  'outputs/LineComments/LineComments.tsx': 'a sent comment’s file and lines, heading its excerpt, which open the diff at its line',
  'chrome/TaskParts/TaskParts.tsx':
    'the parts’ marks in the bar, the whole of which opens them; a part’s row or chip, which opens it in place; Add and Back, a popover’s own head',
  'chrome/TaskParts/WorktreeBody.tsx':
    'the branch it goes into, a chip in its line that opens Work toward in place; the bar of what it changed, which folds its files',
  'setup/ToolTiles/ToolParts.tsx':
    'a dashed tile, the whole of which adds one; a role’s round switch with its name under it; a project’s mark and name, pressed in or out',
  'setup/ToolTiles/AddServerDialog.tsx': 'an agent’s mark and name, pressed in or out, as a project’s are',
  'setup/AgentCatalog/CatalogPicker.tsx':
    'an agent from the registry as a module, its mark, name and what it is, the whole of which connects it',
  'setup/SettingParts/SettingItem.tsx': 'a kept thing’s module on a settings page, the whole of which opens it',
  'setup/SettingParts/SettingInfo.tsx': 'the ⓘ beside a name, which says the rest on hover or focus',
  'setup/RepositoryMap/RepositoryMap.tsx':
    'a repository’s module on the map, its picture, name and folder, the whole of which opens its page',
  /* opens and closes what is below it */
  'thread/Reasoning/Reasoning.tsx': 'the row that folds the reasoning',
  'setup/SettingParts/SettingMore.tsx': 'the quiet line at a section’s foot that folds what few people change',
  'screens/WhatsNew/Releases.tsx': 'a release’s row, which folds its notes under it',
  'outputs/Usage/Usage.tsx': 'the card’s head, which folds its lines',
  'thread/WorkedFor/WorkedFor.tsx': 'the row that folds the work',
  'thread/ReviewLine/ReviewLine.tsx': 'the line that folds a review round’s findings and words',
  'thread/SystemLine/SystemLine.tsx': 'the quiet line of what Althar did, which folds its list; a row of that list, which folds its detail',
  'thread/WorkLine/WorkLine.tsx': 'the line that folds a round’s work; what it looked at, as thumbnails',
  'composer/MergingPill/MergingPill.tsx':
    'the pill of what is merging, its marks in a row, which opens into its card; the card’s head, which folds it back',
  'thread/Checked/Checked.tsx': 'the row of a check, which folds what it printed',
  'thread/Tool/Tool.tsx': 'the rows that fold a call or a run of them, and the path as a link',
  'thread/Terminal/Terminal.tsx': 'the line over a command’s output that folds its earlier lines',
  'thread/Permission/Permission.tsx': 'the allowed line, which folds',
  'thread/Document/Document.tsx': 'the fold at the foot of a document',
  'thread/Step/Step.tsx': 'the caret that opens a step',
  'thread/Diff/Diff.tsx': 'a folded stretch of unchanged lines, which opens in place',
  'thread/Code/CodeLines.tsx': 'a gap in a file’s lines, stretched across them, which shows more of them in place',
  'thread/Evidence/Evidence.tsx': 'the row of a run or a response, which folds what it printed',
  'screens/Home/Home.tsx': 'the line that folds what the loop did since you looked',
  'chrome/PlanGauge/PlanPeek.tsx': 'an agent’s row, which folds its accounts; the line of agents with no reading, which folds why',
  /* an option in a list or a rail */
  'board/ArtifactTile/ArtifactTile.tsx': 'an answer to what its chat asks, one of a row of small chips on the tile',
  'thread/ThreadNavigator/ThreadNavigator.tsx': 'a message’s navigation mark, drawn as a compact tick rather than a labelled action',
  'composer/ModelPick/ModelPick.tsx': 'the picker and its options',
  'composer/PlacePick/PlacePick.tsx': 'the picker of where the workspace’s ask goes, its mark and name, as the model picker’s is',
  'home/ChatList/ChatList.tsx':
    'a chat’s row, its title, state and when, the whole of which opens it; the archived line, which folds the archived',
  'home/Ideas/Ideas.tsx': 'an idea, a sentence of words drawn apart to glide, the whole of which puts it in the composer',
  'composer/ModelBrowser/ModelBrowser.tsx': 'the rail and a model’s row',
  'outputs/ChangeView/ChangeView.tsx': 'a file in the list of what changed',
  'setup/ConnectCard/ConnectCard.tsx': 'the ways in to a service, as large options',
  'setup/ProjectSetup/ProjectSetup.tsx':
    'a new project’s ways in, and where its code lives, as large options; a repository’s row, the whole of which chooses it',
  'setup/SettingsNav/SettingsNav.tsx': 'a section in the list down the side of Settings',
  'thread/Canvas/SaveToRepo.tsx': 'a folder’s row in the tree of where to save, which chooses it, and its caret, which folds it',
  /* a shape of its own */
  'outputs/ShipButton/ShipButton.tsx':
    'a stop’s round mark on How Ship works’ path, joined to the next by its line, which turns that stop on or off',
  'composer/ContextRing/ContextRing.tsx': 'the ring',
  'chrome/LoadMeter/LoadMeter.tsx': 'the meters, drawn in steps as the ring is drawn',
  'chrome/PlanGauge/PlanGauge.tsx': 'the plan gauge, drawn in steps as the load meters are',
  'chrome/Updates/Updates.tsx': 'the updates glyph, drawn turning, marked or as the problem mark by what is under it, beside the meters',
  'composer/Composer/Composer.tsx': 'the dictation button, drawn as your voice',
  'thread/Shots/Shots.tsx': 'a screenshot’s thumbnail',
  'thread/Gallery/Gallery.tsx': 'a screenshot, large, which opens full size',
  'thread/ComputerUse/ComputerUse.tsx': 'the latest view a task took of an app or the display, which opens full size',
  'thread/Inline/Inline.tsx': 'a reference or citation inside prose',
  'thread/Code/CodeRef.tsx': 'a name that names code inside prose, as a chip or as its underlined words',
  'thread/Code/CodeView.tsx': 'a file to open instead, as a path’s chip; the way to the other version, a word at the end of a note',
  'thread/You/You.tsx': 'an attachment’s chip',
  'setup/Charter/Charter.tsx': 'a built-in setting, as an underlined word inside a sentence',
  'coordinator/AutomationCard/AutomationCard.tsx': 'a day of the week, toggled in a row of seven',
  'thread/Furniture/Furniture.tsx': 'the floating jump to the latest',
  'thread/RunCard/RunCard.tsx': 'the line that says why a run failed, in the card’s own words, which opens its console',
  'composer/Behind/Behind.tsx': 'the chip over a task’s composer, its parts parted by hairlines, which opens all of it',
  'composer/DictationPill/DictationPill.tsx': 'the words carried in the pill, stretched across it, which open it',
  'composer/Running/Running.tsx': 'the running pill, and its actions on the sunk bar',
  'setup/ProjectPulse/InkStrip.tsx':
    'an ink’s dot on the strip, round, in the wheel’s copies either side of the one to choose from, which the pointer turns to',
  'setup/ControlCenter/ControlCenter.tsx': 'a module, the whole of which opens it out, and a round switch',
  'setup/Computers/Computers.tsx': 'a workspace’s or a worker’s module, as Control Center draws one, the whole of which opens it',
  'setup/Computers/Cloud.tsx':
    'Althar Cloud’s line, a module as Control Center draws one, the whole of which opens its page; the way back to Computers at that page’s head, a chevron and the word in a pill',
  'home/Island/Island.tsx': 'the mark and the count, on the notch’s black',
  'board/NextRow/NextRow.tsx': 'Start, in a held row’s line, in the line’s own place, words and colour while the row is pointed at',
  'board/SettleWays/SettleWays.tsx': 'Done and the pin in a task’s header, segments of the chip that says where it stands',
  'chrome/TaskHeader/TaskHeader.tsx':
    'the words of the chip that says where a task stands, which open what it waits for, a segment of that chip',
  'chrome/TaskWaits/TaskWaits.tsx':
    'a task’s row in what one waits for, the whole of which opens it; what waits for a task, a segment of its header’s chip',
  'board/ScratchShelf/ScratchShelf.tsx': 'a chat on Scratch, the whole of its row, its title, last words and when, which opens it',
  'thread/Asides/Asides.tsx':
    'a pill over the coordinator’s conversation, a tab with its mark or a live dot, the × inside an aside’s pill that clears it, and the older ones’ pill, which opens their menu',
  'coordinator/TaskLaunch/TaskLaunch.tsx': 'the preset, the kicker’s first word in the kicker’s own type, which opens the others',
  'chrome/ProjectHeader/ProjectHeader.tsx': 'the project’s mark and name, the whole of which goes to its board',
  'thread/Canvas/ArtifactHead.tsx': 'the artifact’s title in its head, in the head’s own type, which opens the others',
  'thread/Canvas/CanvasPanel.tsx': 'a comment’s numbered pin, the mark it has on the page, which shows it there',
  /* close to a primitive, not yet moved onto one */
  'files/FileViewer/Bar.tsx': 'how large a file shows, a number in the bar between its zoom’s two buttons, pressed to fit the width',
  'files/Sheet/SheetView.tsx': 'a sheet’s tab at the foot of its workbook, as a spreadsheet’s are',
  'chrome/BackCrumb/BackCrumb.tsx': 'a ChromeButton that is never pressed',
}

const sources = import.meta.glob<string>('../src/**/*.tsx', { query: '?raw', import: 'default', eager: true })
const OWN = /^(primitives|storybook|fixtures)\/|\.stories\.tsx$|^chrome\/ChromeButton\//

const plain = Object.entries(sources)
  .map(([path, source]) => [path.replace('../src/', ''), source] as const)
  .filter(([path, source]) => !OWN.test(path) && /<button[\s>]/.test(source))
  .map(([path]) => path)

describe('buttons', () => {
  it('come from the primitives, or are listed with why they can’t', () => {
    expect(plain.filter((path) => !(path in PLAIN))).toEqual([])
  })

  it('are listed only while the file still has one', () => {
    expect(Object.keys(PLAIN).filter((path) => !plain.includes(path))).toEqual([])
  })
})
