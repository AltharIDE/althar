import { composeStories } from '@storybook/react-vite'
import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

/*
 * Every story renders, and every play function passes, in jsdom. A story is
 * a state the component must support, so this is the component suite's
 * floor; behaviour a play cannot reach is tested beside it.
 */
export type StoryFile = Parameters<typeof composeStories>[0]
/* What composeStories gives back, as far as this suite uses it; its own type is lost to Object.entries. */
interface Runnable {
  run: (context: { testingLibraryRender: typeof render }) => Promise<void>
}

/*
 * Plays that need what only a browser has run in Storybook only. A closed
 * Fold is inert, which removes it from the accessibility tree in a browser;
 * Testing Library in jsdom does not know inert, so it still finds what is
 * inside. A click on a label forwards a pointer event jsdom cannot clone.
 * And jsdom lays nothing out, so a play that measures a size reads 0, as a drag along the tabs does. Nor has it a
 * canvas for a terminal to draw on, and a terminal that isn't drawn takes no keys, its find's among them.
 */
const BROWSER_ONLY = new Set<string>([
  'thread/ThreadNavigator/ThreadNavigator.stories.tsx#WithScreenshot',
  'thread/ThreadNavigator/ThreadNavigator.stories.tsx#WithScreenshots',
  'thread/ThreadNavigator/ThreadNavigator.stories.tsx#WithScreenshotsInNarrowPane',
  'thread/TaskFace/TaskFace.stories.tsx#ScrolledUp',
  'thread/TaskFace/TaskFace.stories.tsx#ScrolledUpDark',
  'thread/TaskFace/TaskFace.stories.tsx#ScrolledUpWithOnePill',
  'thread/TaskFace/TaskFace.stories.tsx#ScrolledUpWithOnePillDark',
  'thread/TaskFace/TaskFace.stories.tsx#ScrolledUpWithTwoPills',
  'thread/TaskFace/TaskFace.stories.tsx#ScrolledUpWithTwoPillsDark',
  'thread/TaskFace/TaskFace.stories.tsx#ScrolledUpWrapped',
  'thread/TaskFace/TaskFace.stories.tsx#ScrolledUpWrappedDark',
  'primitives/Fold/Fold.stories.tsx#Opening',
  'thread/Snippet/Snippet.stories.tsx#ShowingAll',
  'thread/WorkedFor/WorkedFor.stories.tsx#Opening',
  'setup/Preferences/Preferences.stories.tsx#Groups',
  'primitives/CheckList/CheckList.stories.tsx#Default',
  'composer/Composer/Composer.stories.tsx#EnterEndsDictationAtItsSize',
  'composer/Composer/Composer.stories.tsx#LongDictation',
  'composer/ModelPick/ModelPick.stories.tsx#CrowdedRow',
  'chrome/StatusLine/StatusLine.stories.tsx#FindingInATerminal',
  'chrome/StatusLine/StatusLine.stories.tsx#FindingInATerminalDark',
  'chrome/StatusLine/StatusLine.stories.tsx#FoundNothingInATerminal',
  'chrome/ProjectTabs/ProjectTabs.stories.tsx#Reordering',
  'chrome/ProjectTabs/ProjectTabs.stories.tsx#MissedRelease',
  'board/NextLine/NextLine.stories.tsx#Dragging',
  'board/NextLine/NextLine.stories.tsx#DifferentHeights',
  'board/NextLine/NextLine.stories.tsx#Scrolling',
  'board/NextLine/NextLine.stories.tsx#DraggedAcrossGroups',
  'board/BoardCard/BoardCard.stories.tsx#StartedByALongTitle',
  'board/BoardCard/BoardCard.stories.tsx#StartedByALongTitleNoLink',
  'board/BoardCard/BoardCard.stories.tsx#LongFooters',
  'board/BoardCard/BoardCard.stories.tsx#CrowdedMarks',
  'board/ArtifactTile/ArtifactTile.stories.tsx#PressReaches',
  'thread/Canvas/ArtifactDrawing.stories.tsx#Room',
  'thread/Canvas/ArtifactDrawing.stories.tsx#Short',
  'thread/SelectedWords/SelectedWords.stories.tsx#ScrolledUnderTheBar',
  'thread/SelectedWords/SelectedWords.stories.tsx#ScrolledUnderTheBarDark',
])

/**
 * Runs the stories of the files given. They are split across a few test files
 * by folder, so their stories render on several workers at once; the last of
 * them takes every folder the others don't name, so no story is left out.
 */
export const runStories = (files: Record<string, StoryFile>) => {
  for (const [path, file] of Object.entries(files)) {
    describe(path.replace('../src/', ''), () => {
      const rel = path.replace('../src/', '')
      for (const [name, Story] of Object.entries<Runnable>(composeStories(file))) {
        const id = `${rel}#${name}`
        it.skipIf(BROWSER_ONLY.has(id))(name, async () => {
          await Story.run({ testingLibraryRender: render })
          expect(document.body.childElementCount).toBeGreaterThan(0)
        })
      }
    })
  }
}
