import type { Disk } from './ruleDisk'
import { seeded } from './ruleCorpus'

/*
 * Repositories, remotes and lines no person would write, for what a lead's sandbox lets through to be worked out from:
 * seeded, so the same every run. Each repository is its files alone, on a disk that isn't there (ruleDisk.ts).
 */

/** A repository on a disk: the folder a project works in, and its root. */
export interface Repository {
  readonly folder: string
  readonly root: string
  readonly disk: Disk
}

const PACKAGES = [
  ...['@playwright/test', 'playwright', 'playwright-core', 'electron', 'vitest', 'jest', 'expo', 'react-native', 'react-native-macos'],
  ...['@react-native-community/cli', '@capacitor/ios', '@capacitor/android', 'puppeteer', 'cypress', 'node-gyp', 'better-sqlite3'],
  ...['react', 'vp', 'storybook', 'tsx'],
]
const SCRIPTS = [
  ...['dev', 'dev:web', 'start', 'serve', 'test', 'test:e2e', 'testing', 'e2e', 'playwright', 'screenshots', 'build', 'ios', 'ios:device'],
  ...['ioslint', 'android', 'android:debug', 'install', 'postinstall', 'prepare', '10', '2', 'été'],
]
const BODIES = [
  ...['vite', 'vitest run', 'playwright test shots', 'node scripts/e2e.ts', 'electron .', 'bun run build && electron .', 'bun test'],
  ...[
    'cd web && vp dev',
    'test -d node_modules || npx jest',
    'if not exist node_modules npm ci',
    '(tsx a.ts; vp test run)',
    'expo run:ios',
  ],
  ...[
    'cap run ios --target x',
    'cap sync',
    'react-native run-android',
    'rnc-cli run-ios',
    '',
    ' ',
    'true',
    'a\u00a0b\tc',
    'xcodebuild\nopen .',
  ],
  ...['./gradlew test', '/usr/bin/vitest', '[ -f x ] && jest', 'IF NOT EXIST x\ty', '&&||;', 'playwright', 'react-native run-ios'],
]
const FILES = [
  ...[
    'bun.lock',
    'bun.lockb',
    'pnpm-lock.yaml',
    'yarn.lock',
    'package-lock.json',
    '.yarnrc.yml',
    'pyproject.toml',
    'uv.lock',
    'Cargo.toml',
  ],
  ...['go.mod', 'Gemfile', 'requirements.txt', 'gradlew', 'build.gradle.kts', 'android/settings.gradle', 'android/build.gradle'],
  ...['app/src/main/AndroidManifest.xml', 'android/src/main/AndroidManifest.xml', 'Podfile', 'ios/Podfile', 'ios/App/Podfile'],
  ...[
    'apps/ios/Podfile',
    'apps/other/Podfile',
    'Podfile/keep',
    'node_modules/x/Podfile',
    '.hidden/Podfile',
    'App.xcodeproj/project.pbxproj',
  ],
  ...['mac/App.xcworkspace/contents', 'ios/A/B.xcodeproj/p', 'App.xcodeproj', 'node_modules/.bin/vp', 'node_modules/.bin/tsx'],
]
const WORKSPACES: ReadonlyArray<unknown> = [
  ...[['apps/*'], ['apps/**', 'packages/*'], ['apps/web'], ['apps/web/'], ['!apps/web', 'packages/*/'], { packages: ['apps/*'] }],
  ...[{ packages: 'apps/*' }, 'apps/*', ['/*'], ['*'], ['./packages/a', 'packages/*'], [7, null, 'apps/*'], ['../side'], ['']],
]
const PLACES = ['apps/web', 'apps/mobile', 'apps/ios', 'packages/a', 'packages/B', 'packages/é', 'packages/b', '../side']

/** Every folder a file is in. */
const foldersOf = (files: ReadonlyArray<string>) => {
  const folders = new Set(['/'])
  for (const file of files) for (let at = file.lastIndexOf('/'); at > 0; at = file.lastIndexOf('/', at - 1)) folders.add(file.slice(0, at))
  return [...folders]
}

export const repositoriesOf = (seed: number, count: number): ReadonlyArray<Repository> => {
  const { below, pick, often } = seeded(seed)
  const some = <T>(list: ReadonlyArray<T>, most: number) => Array.from({ length: below(most + 1) }, () => pick(list))
  const manifest = (workspaces: boolean) => {
    if (often(0.04)) return pick(['', '{', '[]', 'null', '7', '{"scripts":"dev"}', '{"dependencies":["expo"]}', '\uFEFF{}'])
    return JSON.stringify({
      ...(often(0.75) ? { name: pick(['shop', '@acme/web', 'web', 'a b']) } : often(0.2) ? { name: 7 } : {}),
      ...(workspaces ? { workspaces: pick(WORKSPACES) } : {}),
      scripts: Object.fromEntries(some(SCRIPTS, 5).map((name) => [name, often(0.05) ? 7 : pick(BODIES)])),
      ...Object.fromEntries(
        ['dependencies', 'devDependencies', 'optionalDependencies', 'peerDependencies']
          .filter(() => often(0.5))
          .map((field) => [field, Object.fromEntries(some(PACKAGES, 2).map((name) => [name, '1']))]),
      ),
    })
  }
  return Array.from({ length: count }, () => {
    const root = '/work/shop'
    const folder = often(0.2) ? `${root}/apps/web` : root
    const files: Record<string, string> = {}
    // A path that is a file has nothing in it.
    const put = (path: string, text: string) => {
      const taken = Object.keys(files).some((other) => other.startsWith(`${path}/`) || path.startsWith(`${other}/`))
      if (!taken) files[path] = text
    }
    if (often(0.95)) put(`${folder}/package.json`, manifest(often(0.6)))
    for (const place of PLACES)
      if (often(0.4))
        put(place.startsWith('../') ? `/work/${place.slice(3)}/package.json` : `${root}/${place}/package.json`, manifest(false))
    for (const file of some(FILES, 5)) put(`${pick([root, folder])}/${file}`, '')
    return { folder, root, disk: { folders: foldersOf(Object.keys(files)), files, links: {} } }
  })
}

/** Git remotes, whole and broken. */
export const REMOTES = [
  ...[
    'git@github.com:acme/shop.git',
    'https://github.com/acme/shop',
    'ssh://git@GitHub.com:22/acme/shop.git',
    'https://GITLAB.com/a/b/c.git/',
  ],
  ...['https://bitbucket.org/acme/shop.git', 'https://git.acme.dev/shop.git', 'git@git.acme.dev:shop.git', 'git@Git.Acme.dev:a/b'],
  ...[
    '/srv/git/shop.git',
    '../shop',
    'C:\\work\\shop',
    'C:/work/shop/x',
    'file:///srv/git/shop.git',
    'file://host/a/b',
    'shop:a/b',
    'shop:a',
    '',
  ],
  ...['ftp://files.acme.dev/a/b', 'git+ssh://git@acme.dev/a/b', 'https://', 'https://[::1]/a/b', 'https://user:pass@github.com/a/b?x#y'],
  ...[
    '  git@github.com:a/b  ',
    ' github.com:a',
    'github.com:a b/c',
    'a@b@c.dev:x/y',
    'https://bücher.example/a/b',
    'ssh://Bücher.example/a/b',
  ],
  ...[
    'https://github.com/a%2Fb',
    'https://github.com/%zz/b',
    'https://github.com/%ff/b',
    'https://github.com/%2',
    'https://github.com/a%2Fb%2',
  ],
  ...[
    'https://github.com/a%2fb.git/',
    'http://127.1/a/b',
    'http://0x7f.1/a',
    'https://github.com./a/b',
    'GIT@GITHUB.COM:A/B',
    'x://y.dev/z',
  ],
  ...[
    'x1://y.dev/z',
    '1.2.3.4:a/b',
    'host.dev:/srv/a/b.git',
    'git@github.com:a\n/b',
    'git@github.com:acme/.git',
    'https://github.com/a/b.git.git',
  ],
  ...[
    'https://github.com:99999/a/b',
    'https://git hub.com/a/b',
    'git://github.com/a/b',
    'ssh://github.com',
    'ssh:///a/b',
    'http:///github.com/a/b',
  ],
  ...['kafé.dev:a/b', 'a.b:c', '.:a', 'a.:b', '\u00a0git@github.com:a/b', 'https:github.com/a/b', 'https:/\\github.com/a/b://'],
]
