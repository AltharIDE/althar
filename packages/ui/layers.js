/*
 * The kit's layers, top to bottom (ARCHITECTURE.md, "Layers"; lint/layers.js checks them). A module imports from its
 * own area and the layers below it, never from one above: lib ← foundations ← primitives ← the eleven areas of parts ←
 * screens. The parts' areas are apart: none imports another, and where one needs another's part inside it, it takes a
 * slot the consumer fills. Stories, fixtures and Storybook's own pages are above everything, so they compose any part
 * and nothing else imports them. Every module under src/ is placed here, by its folder; a new area picks its layer. An
 * exception is an import that still points up or across, with why: each one is debt, paid by moving what both need
 * down. Type imports may point anywhere: they load nothing.
 *
 * It is the kit's structure table too (lint/tables.js, lint/structure.js): a file it names at the root is an entry,
 * and a folder it names is where code may live. A folder named after the component it holds keeps that name, in
 * PascalCase (lint/names.js).
 */

/* Why the imports across the parts' areas that are still there are there, and where what they take belongs. */
const READS =
  "The thread's ways of reading (Markdown, a Diff, a picture full size, a check's result) draw what a task made too: they belong in primitives, where every area can import them."
const LOAD =
  "Settings' Computers draws each workspace's and worker's load as the meter's peek does, with its words (load.ts) and its rows' styles: they belong in primitives, under both."

export const layers = {
  root: 'packages/ui/src',
  file: 'packages/ui/layers.js',
  layers: [
    {
      /* What shows the kit, Storybook's own pages among it, and the demo world it shows it in. */
      name: 'stories',
      modules: ['**/*.stories.tsx', 'fixtures/**', 'storybook/**'],
    },
    {
      /* Whole screens made from the parts, and the opening's drawing parts, which take the launch's timeline. */
      name: 'screens',
      modules: ['screens/**', 'opening.ts'],
    },
    {
      /* The eleven areas of parts, each on an entry of its own, none importing another. */
      name: 'parts',
      apart: true,
      areas: {
        files: ['files/**'],
        thread: ['thread/**'],
        composer: ['composer/**'],
        coordinator: ['coordinator/**'],
        board: ['board/**'],
        dock: ['dock/**'],
        home: ['home/**'],
        outputs: ['outputs/**'],
        browser: ['browser/**'],
        chrome: ['chrome/**'],
        setup: ['setup/**'],
      },
    },
    {
      /* General parts: buttons, menus, popovers, fields, panels. */
      name: 'primitives',
      modules: ['primitives/**'],
    },
    {
      /* Icons, brand and project marks, the light, the vocabularies, the system's keys, and the review seal, a mark of its own. */
      name: 'foundations',
      modules: ['foundations/**', 'seal/**'],
    },
    {
      /* Helpers that know nothing of Althar: motion, code and commands as text, and a component's plumbing. */
      name: 'lib',
      modules: ['lib/**'],
    },
  ],
  exceptions: [
    { from: 'files/Notebook/NotebookView.tsx', to: 'thread/Markdown/Markdown.tsx', why: READS },
    { from: 'files/Notebook/NotebookView.tsx', to: 'thread/Code/CodeLines.tsx', why: READS },
    { from: 'files/Rows/RowsView.tsx', to: 'thread/Table/Table.tsx', why: READS },
    { from: 'files/Rows/RowsView.tsx', to: 'thread/Table/columns.ts', why: READS },
    { from: 'outputs/ChangeView/ChangeView.tsx', to: 'thread/Diff/Diff.tsx', why: READS },
    { from: 'outputs/ChangeView/ChangeView.tsx', to: 'thread/Markdown/Markdown.tsx', why: READS },
    { from: 'outputs/ChangeView/ChangeView.tsx', to: 'thread/Markdown/changes.ts', why: READS },
    { from: 'outputs/ChangeView/ChangeView.tsx', to: 'thread/Reviewer/FindingNote.tsx', why: READS },
    { from: 'outputs/PostScreenshots/PostScreenshots.tsx', to: 'thread/Lightbox/Lightbox.tsx', why: READS },
    { from: 'outputs/WhatItMade/WhatItMade.tsx', to: 'thread/Checked/Checked.tsx', why: READS },
    { from: 'outputs/WhatItMade/WhatItMade.tsx', to: 'thread/Lightbox/Lightbox.tsx', why: READS },
    { from: 'outputs/WhatItMade/WhatItMade.tsx', to: 'thread/Markdown/Markdown.tsx', why: READS },
    { from: 'setup/ProjectNotes/ProjectNotes.tsx', to: 'thread/Markdown/Markdown.tsx', why: READS },
    {
      from: 'outputs/WhatItMade/WhatItMade.tsx',
      to: 'thread/Shell/Shell.tsx',
      why: 'What a task made opens a picture through the host the thread asks, ThreadShellProvider: the host belongs below the parts, as their one context.',
    },
    { from: 'setup/Computers/Cloud.tsx', to: 'chrome/LoadMeter/load.ts', why: LOAD },
    { from: 'setup/Computers/Cloud.tsx', to: 'chrome/LoadMeter/LoadPeek.module.css', why: LOAD },
    { from: 'setup/Computers/Computers.tsx', to: 'chrome/LoadMeter/LoadPeek.tsx', why: LOAD },
    { from: 'setup/Preferences/Preferences.tsx', to: 'chrome/LoadMeter/load.ts', why: LOAD },
    {
      from: 'composer/ContextRing/ContextRing.tsx',
      to: 'outputs/Usage/Usage.tsx',
      why: "The context ring says how full a window is as the plan's windows do (usageFigure, usageWhat): those words belong in foundations.",
    },
    {
      from: 'composer/MergingPill/MergingPill.tsx',
      to: 'thread/MergeLine/MergeLine.tsx',
      why: "The merging pill says where a merge stands in the merge line's words (mergeLineText): they belong in foundations, beside the vocabulary's.",
    },
    {
      from: 'thread/CheckoutAsk/CheckoutAsk.tsx',
      to: 'board/BoardCard/Chips.tsx',
      why: "Asking to check a task's work out lists its files as a board card's chips do: FileChips belongs in primitives, as a part two areas share.",
    },
    {
      from: 'thread/Canvas/ArtifactHead.tsx',
      to: 'chrome/BackCrumb/BackCrumb.tsx',
      why: "An artifact in a tab of its own is headed by the window's title bar and its way back: the head belongs in chrome, or takes them as slots.",
    },
    {
      from: 'thread/Canvas/ArtifactHead.tsx',
      to: 'chrome/TitleBar/TitleBar.tsx',
      why: "An artifact in a tab of its own is headed by the window's title bar and its way back: the head belongs in chrome, or takes them as slots.",
    },
  ],
}
