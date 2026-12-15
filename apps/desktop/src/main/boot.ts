import { homedir } from 'node:os'

import { app } from 'electron'

import { keepCompiled } from '../startup/compileCache'
import { compiledFolderOf } from './places/windowFolder'

/*
 * Where Electron's main process starts (package.json's main): V8's compiled
 * code is kept from here on (startup/compileCache.ts), and then the main process
 * itself is loaded (main.ts), which is most of what there is to compile.
 * The load is awaited, so all of main.ts runs before the app is ready, as it
 * did when it was the entry. Keeping the compiled code is only quicker: where
 * it can't be kept, the launch goes on without it. The language is chosen
 * between the two.
 */
const kept = compiledFolderOf(process.env.ALTHAR_PROFILE, () => app.getPath('appData'))
if (kept !== null) keepCompiled(kept)
// The language before anything that says something loads, so what a module reads as it loads is in it (preferences/language.ts).
const { savedLanguage, putLanguageInUse } = await import('./preferences/language')
const { locations } = await import('./places/locations')
putLanguageInUse(savedLanguage(locations(process.env, process.platform, homedir()).profile))
await import('./main')
