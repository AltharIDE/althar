/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds. src/ has no entry at its root: each process's entry is in its
 * own folder, where its Vite config names it (ARCHITECTURE.md, "Processes").
 */
export const structure = {
  root: 'apps/desktop/src',
  file: 'apps/desktop/structure.js',
  entries: [],
  folders: [
    { path: 'channels', purpose: 'Every channel between the window and the main process, one entry each' },
    {
      path: 'startup',
      purpose:
        "What main, the preload and the window share of starting: the local startup steps, and V8's compiled code kept between launches; and the language main chose, as the runtime's process reads it",
    },
    {
      path: 'workspaces',
      purpose:
        "Workspaces on other computers and workers added over SSH, as main, the preload, the window and the connection's process share them",
    },
    {
      path: 'main',
      purpose:
        'The main process: main.ts puts its parts together and boot.ts is where Electron starts it; every other module is in the folder of its part',
    },
    { path: 'main/ipc', purpose: "Main's end of the channels to the window, and what a window on another computer's workspace may reach" },
    {
      path: 'main/windows',
      purpose: "Althar's own windows: opened on their workspace, locked down, dressed by platform and desktop, light or dark, the menu",
    },
    { path: 'main/edge', purpose: 'The edge of the screen: where Althar shows, and drawing it' },
    { path: 'main/preferences', purpose: "The app's own preferences, typed, kept and held for this launch, and opening at login" },
    { path: 'main/attention', purpose: 'What the runtime says needs the person: notifications, the Dock’s count, the Mac kept awake' },
    { path: 'main/runtimeProcess', purpose: "The runtime's utility process: started and restarted, its attention, a store it can't serve" },
    { path: 'main/diagnostics', purpose: 'This launch as its logs tell it, the thread running late, crash reports and usage data' },
    { path: 'main/places', purpose: 'Where Althar keeps things, and the folders, files and pictures the window is handed' },
    {
      path: 'main/files',
      purpose: "The files a thread shows, streamed to the window's viewer, and the viewer's own code, which it runs apart",
    },
    {
      path: 'main/system',
      purpose: "What only main can reach of the system: the app's icon, the clipboard, sounds, dictation, the keychain",
    },
    { path: 'main/quit', purpose: 'Quitting with work under way' },
    { path: 'main/updates', purpose: 'Updates, and the updater wired to Electron' },
    {
      path: 'main/browser',
      purpose: 'The pages beside the conversations, the bridge the runtime’s tools reach them by, and agents’ screenshots',
    },
    { path: 'main/canvases', purpose: 'The canvases of boards, served to the window' },
    { path: 'main/computer', purpose: "Computer use, from main's side" },
    { path: 'main/workspaces', purpose: "Workspaces on other computers and workers over SSH, and a worker's run seen from the window" },
    { path: 'main/report', purpose: 'Report a problem: what a report holds, put together in main' },
    { path: 'preload', purpose: "The bridge between the window and main: the preload's end of the channels, on the window's Host" },
    {
      path: 'renderer',
      purpose: 'The window: its entries and router at the root, the data layer in data/, a folder for each feature, and shared/',
    },
    { path: 'runtime', purpose: 'The runtime, started through its Host port in its utility process and serving each window’s port' },
    {
      path: 'runtime/parent',
      purpose:
        "What started the runtime and keeps it: Electron's main over the parent port, or the native app over one pipe carrying its windows' connections too",
    },
    { path: 'runtime/testing', purpose: 'The conformance harness’s hold on the runtime, in a build with the test hooks alone' },
    { path: 'runtime/profile', purpose: 'A profile the runtime can’t serve: open in another Althar, or a newer Althar’s' },
    { path: 'speech', purpose: "Dictation's speech process" },
    {
      path: 'connection',
      purpose: 'The utility process that connects a window to a workspace on another computer, inspects a host and pairs',
    },
    { path: 'computer', purpose: "Computer use's own utility process, and the native driver it speaks to" },
    { path: 'overlay', purpose: "Point and comment's overlay and a canvas's page parts, each bundled on its own into a page" },
    { path: 'logs', purpose: 'What a report hides, shared by the main process and the runtime’s' },
  ],
}
