import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync } from 'node:fs'
import { join } from 'node:path'

/*
 * The web helper as Windows' people get it: CEF's starter program under the helper's name, the helper as the DLL of the same name it
 * loads, and the one DLL of CEF's the starter wants beside it. Only that starter has Chromium's sandbox built in
 * (crates/web-helper/src/sandbox.rs). The rest of CEF is fetched the first time a page opens, as everywhere.
 *
 * The starter refuses a DLL that isn't signed as it is: all three are unsigned, or all three are signed by the same name.
 *
 *   bun scripts/package/windowsHelper.ts <folder> [profile]     # builds it, and puts it together there; prints the program
 */

const native = join(import.meta.dirname, '..', '..')

/** The files a release signs together, or not at all. */
export const HELPER_FILES = ['althar-web-helper.exe', 'althar-web-helper.dll', 'chrome_elf.dll'] as const

/** Builds the helper for CEF's starter with a Cargo profile, into `folder`; the program to start. */
export const windowsHelper = (folder: string, profile: string, env: NodeJS.ProcessEnv = process.env): string => {
  execFileSync('cargo', ['rustc', '--locked', '--profile', profile, '-p', 'althar-web-helper', '--lib', '--crate-type', 'cdylib'], {
    cwd: native,
    stdio: ['ignore', 'inherit', 'inherit'],
    env,
  })
  // CEF's own files are beside what cargo builds, where cef-dll-sys puts them.
  const built = join(env.CARGO_TARGET_DIR ?? join(native, 'target'), profile)
  mkdirSync(folder, { recursive: true })
  const [program, library, elf] = HELPER_FILES
  copyFileSync(join(built, 'bootstrap.exe'), join(folder, program))
  copyFileSync(join(built, 'althar_web_helper.dll'), join(folder, library))
  copyFileSync(join(built, elf), join(folder, elf))
  return join(folder, program)
}

if (import.meta.main) {
  const [folder, profile = 'release'] = process.argv.slice(2)
  if (folder === undefined) throw new Error('Say the folder the helper goes in.')
  windowsHelper(folder, profile)
}
