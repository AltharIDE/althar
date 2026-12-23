/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds. A locale is a folder of the same files as `en/`.
 */
export const structure = {
  root: 'packages/words/src',
  file: 'packages/words/structure.js',
  entries: [
    { path: 'index.ts', purpose: "The package's one entry: the words in use, the locales there are and how one is chosen" },
    { path: 'locale.ts', purpose: 'Which locale a person gets, and where a locale is not key for key with English' },
    { path: 'formats.ts', purpose: 'Numbers, plurals and lists in a locale, for the locale files' },
    { path: 'pseudo.ts', purpose: 'English marked and accented, to see on screen which words come from no locale file' },
  ],
  folders: [
    { path: 'en', purpose: 'English: the source of every other locale, and of their type' },
    { path: 'en/errors', purpose: 'What a client says of an error’s code' },
    { path: 'en/kit', purpose: 'The UI kit’s words, a file for each of its areas' },
    { path: 'en/app', purpose: 'The window’s words, a file for each of its areas' },
    { path: 'en/app/projects', purpose: 'Home, a project’s board and what is around them' },
    { path: 'en/app/shared', purpose: 'What several of the window’s screens say' },
    { path: 'en/main', purpose: 'The words of the processes outside the window: menus, notifications, dialogs, the report' },
  ],
}
