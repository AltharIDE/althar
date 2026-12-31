import { hostOf, runsOutside } from '@althar/contracts'
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { Policies } from '../../../src/policy/policies'
import { Launches } from '../../../src/workspace/launches/launches'
import { Projects } from '../../../src/workspace/projects/projects'
import { essentials } from '../../../src/store/tools/toolCalls'
import * as Runtime from '../../../src/runtime'
import {
  ALWAYS,
  commandsIn,
  hostsIn,
  hostsOfRemote,
  hostsOfTracker,
  runCommandsOf,
  setupCommandsOf,
  withEdits,
  writesIn,
} from '../../../src/policy/rules/sandboxReach'
import { agents, SECRET_PLACES } from '@althar/provider-adapters'
import { cachesOf, TOOL_PLACES } from '../../../src/policy/rules/toolPlaces'
import { namedRunIn, runCommandIn } from '../../../src/kit/machine/runCommand'
import { Sessions } from '../../../src/sessions/sessions'
import { upFrontSaid } from '../../../src/sessions/state'
import { fakeSandbox, repository, runtime, sessionMetas, turns, until } from '../../support/support'

/*
 * What a lead's sandbox lets through from the start: commands it runs
 * outside it, worked out from the project's packages, scripts and what is
 * kept for how it runs, and hosts it reaches without asking, from its
 * remotes, its package managers and the trackers Althar is connected to.
 * The person's edits hold over what is worked out, and a host goes in only
 * where the rules would let a request for it through without anyone.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })

/** A folder with a package.json, a lockfile and what else is given, not a repository. */
const folder = (manifest: Readonly<Record<string, unknown>>, files: Readonly<Record<string, string>> = {}) => {
  const path = mkdtempSync(join(tmpdir(), 'althar-reach-'))
  writeFileSync(join(path, 'package.json'), JSON.stringify(manifest))
  for (const [name, body] of Object.entries(files)) {
    mkdirSync(join(path, name, '..'), { recursive: true })
    writeFileSync(join(path, name), body)
  }
  return path
}

/** A repository on GitHub with Playwright and Electron, end-to-end tests and a bun lockfile, as this one is. */
const desktopApp = () => {
  const path = repository()
  writeFileSync(
    join(path, 'package.json'),
    JSON.stringify({
      name: 'meridian',
      scripts: { dev: 'vite', test: 'vitest', 'test:e2e': 'node scripts/e2e.ts', check: 'tsc' },
      devDependencies: { '@playwright/test': '1', electron: '38', vitest: '4' },
    }),
  )
  writeFileSync(join(path, 'bun.lock'), '{}\n')
  git(path, 'add', '.')
  git(path, 'commit', '-q', '-m', 'Packages')
  git(path, 'remote', 'add', 'origin', 'git@github.com:acme/meridian.git')
  return path
}

describe('what a repository says its leads run outside the sandbox', () => {
  it('names the tools its packages bring, by its package manager, and its test scripts', () => {
    const root = folder(
      {
        name: 'shop',
        workspaces: ['apps/*'],
        scripts: { test: 'vitest', build: 'vite build' },
        devDependencies: { vitest: '4' },
      },
      {
        'pnpm-lock.yaml': '',
        'apps/web/package.json': JSON.stringify({
          name: 'web',
          scripts: { test: 'vitest', e2e: 'playwright test', dev: 'vite' },
          devDependencies: { playwright: '1', jest: '30' },
        }),
      },
    )
    assert.deepStrictEqual(commandsIn(root), [
      'pnpm exec playwright',
      'pnpm exec vitest',
      'pnpm exec jest',
      'pnpm run test',
      'pnpm run e2e',
      'pnpm run dev',
    ])
  })

  it('names the tools a Bun project brings, and nothing for its scripts, which stay in the sandbox', () => {
    const root = folder(
      { name: 'althar', workspaces: ['apps/*'], scripts: { test: "bun --filter '*' test", 'test:e2e': "bun --filter '*' test:e2e" } },
      {
        'bun.lock': '{}',
        'node_modules/.bin/vp': '',
        'apps/desktop/package.json': JSON.stringify({
          name: '@althar/desktop',
          scripts: {
            test: 'vp test run',
            'test:e2e': 'node scripts/e2e.ts',
            screenshots: 'playwright test shots',
            dev: 'bun run build && electron .',
          },
          devDependencies: { '@playwright/test': '1' },
        }),
      },
    )
    // Only the tool its packages bring, in Althar's own words for it.
    assert.deepStrictEqual(commandsIn(root), ['bunx playwright'])
    assert.deepStrictEqual(
      ['bun run test:e2e', '/opt/bin/bun x', 'bunx playwright', 'node scripts/e2e.ts', 'bundle exec rspec'].map(runsOutside),
      [false, false, true, true, true],
    )
  })

  it('names npm’s, pnpm’s and Yarn’s scripts by their names, never by their bodies', () => {
    const scripts = {
      test: 'node scripts/test.js',
      'test:unit': 'node scripts/unit.js',
      'test:e2e': 'MODE=e2e node scripts/e2e.js',
      dev: 'node server.js',
      start: 'node server.js --production',
      e2e: 'node scripts/e2e.js',
    }
    for (const lockfile of ['bun.lock', 'pnpm-lock.yaml', 'yarn.lock', 'package-lock.json']) {
      const commands = commandsIn(folder({ name: 'shop', scripts }, { [lockfile]: '' }))
      for (const body of Object.values(scripts)) assert.notInclude(commands, body)
      for (const command of commands) assert.match(command, /^(npm|pnpm|yarn) run [\w:.-]+$/)
    }
    assert.deepStrictEqual(commandsIn(folder({ name: 'shop', scripts }, { 'pnpm-lock.yaml': '' })), [
      'pnpm run test',
      'pnpm run test:unit',
      'pnpm run test:e2e',
      'pnpm run dev',
      'pnpm run start',
      'pnpm run e2e',
    ])
  })

  it('leaves out a script or a workspace whose name is more than one plain word', () => {
    const root = folder(
      {
        name: 'shop',
        workspaces: ['apps/*'],
        scripts: {
          'test:e2e': 'playwright test',
          'test && more': 'true',
          'test:two words': 'true',
          'test:$(name)': 'true',
          'test;more': 'true',
          '--e2e': 'true',
        },
        dependencies: { '@capacitor/ios': '8' },
      },
      {
        'pnpm-lock.yaml': '',
        'apps/web/package.json': JSON.stringify({ name: 'web two words', scripts: { ios: 'cap run ios', 'ios:device': 'cap run ios' } }),
        'apps/app/package.json': JSON.stringify({ name: '@shop/app', scripts: { ios: 'cap run ios' } }),
      },
    )
    const commands = commandsIn(root, root, 'darwin')
    assert.include(commands, 'pnpm run test:e2e')
    assert.include(commands, 'pnpm --filter @shop/app ios')
    for (const command of commands) {
      assert.notMatch(command, /[;&|$()<>`'"\\]/)
      assert.notInclude(command, 'two words')
      assert.notInclude(command, 'more')
      assert.notInclude(command, '--e2e')
    }
  })

  it('names none where it has no packages, and npm’s where no lockfile says', () => {
    assert.deepStrictEqual(commandsIn(mkdtempSync(join(tmpdir(), 'althar-reach-'))), [])
    assert.deepStrictEqual(commandsIn(folder({ name: 'tool', devDependencies: { electron: '38' } })), ['npx electron'])
  })

  it('finds native commands for an Expo workspace before prebuild, including its package runner', () => {
    const root = folder(
      { name: 'shop', workspaces: ['apps/*'] },
      {
        'bun.lock': '',
        'apps/mobile/package.json': JSON.stringify({ name: 'mobile', dependencies: { expo: '58', 'react-native': '0.88' } }),
      },
    )
    assert.sameMembers(
      [...commandsIn(root, root, 'darwin')],
      [
        'xcrun simctl',
        'xcodebuild',
        'pod install',
        'bundle exec pod install',
        'xcrun devicectl',
        'xcrun xctrace',
        'expo run:ios',
        'npx expo run:ios',
        'bunx expo run:ios',
        'emulator',
        'gradle',
        './gradlew',
        './android/gradlew',
        'expo run:android',
        'npx expo run:android',
        'bunx expo run:android',
      ],
    )
    assert.deepStrictEqual(commandsIn(root, root, 'linux'), [])
  })

  it('recognizes native iOS files and React Native packages without opting other repositories into Expo', () => {
    const apple = folder({ name: 'native' }, { 'ios/Native.xcodeproj/project.pbxproj': '' })
    const pods = folder({ name: 'pods' }, { 'ios/App/Podfile': '' })
    const named = folder({ name: 'native' }, { 'MyApp/MyApp.xcworkspace/contents.xcworkspacedata': '' })
    const nested = folder({ name: 'native' }, { 'apps/ios/Foo.xcodeproj/project.pbxproj': '' })
    const mac = folder({ name: 'mac', dependencies: { 'react-native-macos': '0.81' } })
    const reactNative = folder({ name: 'react-native-app', dependencies: { 'react-native': '0.88' } })
    for (const root of [apple, pods, named, nested, mac, reactNative]) {
      assert.includeMembers([...commandsIn(root, root, 'darwin')], ['xcrun simctl', 'xcodebuild', 'pod install', 'xcrun devicectl'])
      assert.notInclude(commandsIn(root, root, 'darwin'), 'expo run:ios')
    }
    assert.notInclude(commandsIn(apple, apple, 'darwin'), 'emulator')
    const unrelated = folder(
      { name: 'web', scripts: { ios: 'echo ios', 'android:lint': 'echo android' } },
      { 'app.json': '{}', 'ios/README.md': '', 'node_modules/dependency/Podfile': '' },
    )
    assert.deepStrictEqual(commandsIn(unrelated, unrelated, 'darwin'), [])
  })

  it('routes the React Native CLI and native Yarn scripts from a bare React Native checkout', () => {
    const root = folder(
      {
        name: 'mobile',
        dependencies: { 'react-native': '0.88', '@react-native-community/cli': '20' },
        scripts: { ios: 'react-native run-ios', 'android:debug': 'rnc-cli run-android', android: 'react-native run-android' },
      },
      { 'yarn.lock': '' },
    )
    assert.includeMembers(
      [...commandsIn(root, root, 'darwin')],
      [
        'react-native run-ios',
        'npx react-native run-ios',
        'yarn react-native run-android',
        'npx @react-native-community/cli run-ios',
        'npx @react-native-community/cli run-android',
        'rnc-cli run-android',
        'yarn rnc-cli run-android',
        'yarn run ios',
        'yarn android',
        'yarn run android:debug',
      ],
    )
  })

  it('names Expo npm scripts by platform, including variants', () => {
    const root = folder({
      name: 'mobile',
      dependencies: { expo: '58' },
      scripts: { ios: 'expo run:ios', android: 'expo run:android', 'ios:device': 'expo run:ios --device', ioslint: 'eslint .' },
    })
    const commands = commandsIn(root, root, 'darwin')
    assert.includeMembers([...commands], ['npm run ios', 'npm run android', 'npm run ios:device'])
    assert.notInclude(commands, 'npm run ioslint')
  })

  it('routes Capacitor run and sync per installed platform, including the workspace runner', () => {
    const root = folder(
      { name: 'mobile', workspaces: ['apps/*'] },
      {
        'pnpm-lock.yaml': '',
        'apps/mobile/package.json': JSON.stringify({
          name: 'mobile-app',
          dependencies: { '@capacitor/ios': '8' },
          scripts: { 'ios:debug': 'cap run ios', android: 'echo absent' },
        }),
      },
    )
    const commands = commandsIn(root, root, 'darwin')
    assert.includeMembers(
      [...commands],
      [
        'xcrun simctl',
        'cap run ios',
        'npx cap run ios',
        'pnpm exec cap run ios',
        'npx cap sync',
        'pnpm exec cap sync',
        'pnpm --filter mobile-app ios:debug',
      ],
    )
    assert.notIncludeMembers([...commands], ['npx cap run android', 'pnpm run android', 'emulator'])
    const android = folder({ name: 'mobile', dependencies: { '@capacitor/android': '8' } }, { 'bun.lock': '' })
    assert.includeMembers(
      [...commandsIn(android, android, 'darwin')],
      ['bunx cap sync', 'npx cap run android', 'bunx cap run android', 'emulator'],
    )
    assert.notInclude(commandsIn(android, android, 'darwin'), 'xcrun simctl')
  })

  it('runs a Bun native script’s platform tool through its runner, and nothing else its body says', () => {
    const root = folder(
      {
        name: 'mobile',
        dependencies: { '@capacitor/ios': '8' },
        scripts: { 'ios:device': 'node prepare-ios.js && cap run ios --target test' },
      },
      { 'bun.lock': '' },
    )
    const commands = commandsIn(root, root, 'darwin')
    assert.include(commands, 'bunx cap run ios')
    assert.notInclude(commands, 'node prepare-ios.js')
    assert.notInclude(commands, 'bun run ios:device')
  })
  it('distinguishes Android projects from other Gradle builds and sees files at the repository root', () => {
    const android = folder({ name: 'native' }, { 'android/settings.gradle.kts': '', 'app/package.json': '{}' })
    assert.sameMembers([...commandsIn(join(android, 'app'), android, 'darwin')], ['emulator', 'gradle', './gradlew', './android/gradlew'])
    const gradle = folder({ name: 'jvm' }, { 'build.gradle': '' })
    assert.deepStrictEqual(commandsIn(gradle, gradle, 'darwin'), ['gradle', './gradlew'])
  })

  it('reads a kept setup by how each command starts, and a kept run command whole, without what only tests or changes folder', () => {
    assert.deepStrictEqual(setupCommandsOf('test -d node_modules || bun install --frozen-lockfile'), ['bun install'])
    assert.deepStrictEqual(setupCommandsOf('if not exist node_modules npm ci'), ['npm ci'])
    assert.deepStrictEqual(setupCommandsOf('uv sync && (cd web && pnpm install)'), ['uv sync', 'pnpm install'])
    assert.deepStrictEqual(runCommandsOf('cd apps/desktop && bunx  storybook dev --port 6116'), ['bunx storybook dev --port 6116'])
    assert.deepStrictEqual(runCommandsOf('bun --filter @althar/ui storybook'), ['bun --filter @althar/ui storybook'])
  })

  it('says how a repository runs by a script or a target it names, and nothing for a Procfile', () => {
    const procfile = mkdtempSync(join(tmpdir(), 'althar-reach-'))
    writeFileSync(join(procfile, 'Procfile'), 'web: node server.js\n')
    // Still how it runs, for Run.
    assert.strictEqual(runCommandIn(procfile)?.command, 'node server.js')
    assert.isNull(namedRunIn(procfile))
    // A Makefile beside it isn't how it runs either: the Procfile is.
    writeFileSync(join(procfile, 'Makefile'), 'dev:\n\tnode server.js\n')
    assert.isNull(namedRunIn(procfile))
    const make = mkdtempSync(join(tmpdir(), 'althar-reach-'))
    writeFileSync(join(make, 'Makefile'), 'dev:\n\tnode server.js\n')
    assert.strictEqual(namedRunIn(make), 'make dev')
    assert.strictEqual(namedRunIn(folder({ name: 'web', scripts: { dev: 'node server.js' } }, { 'pnpm-lock.yaml': '' })), 'pnpm run dev')
    assert.isNull(namedRunIn(mkdtempSync(join(tmpdir(), 'althar-reach-'))))
  })

  it('runs hand-started dev servers and test runners outside, with their usual launchers', () => {
    assert.includeMembers(
      [...ALWAYS],
      [
        'ps',
        'env -i',
        'next dev',
        'npx next dev',
        'bunx vite',
        'pnpm exec vitest',
        'yarn jest',
        'npm run dev',
        'pnpm test',
        'bunx vp test',
      ],
    )
    assert.isTrue(ALWAYS.every(runsOutside))
  })

  it('routes Launch Services, AppleScript and Docker clients on macOS while keeping other native tools project-specific', () => {
    for (const command of ['open', 'osascript', 'docker', 'docker-compose']) {
      assert.strictEqual(ALWAYS.includes(command), process.platform === 'darwin')
    }
    assert.notIncludeMembers([...ALWAYS], ['xcrun simctl', 'emulator', 'gradle', 'security', 'screencapture'])
  })
})

describe('what a project says its leads reach without asking', () => {
  it('names a remote’s code host, with its API and where it serves files, or the one host it names', () => {
    assert.deepStrictEqual(hostsOfRemote('git@github.com:acme/shop.git'), [
      'github.com',
      'api.github.com',
      'codeload.github.com',
      'raw.githubusercontent.com',
      'objects.githubusercontent.com',
      'release-assets.githubusercontent.com',
    ])
    assert.deepStrictEqual(hostsOfRemote('https://bitbucket.org/acme/shop.git'), ['bitbucket.org', 'api.bitbucket.org'])
    assert.deepStrictEqual(hostsOfRemote('https://git.acme.dev/shop.git'), ['git.acme.dev'])
    assert.deepStrictEqual(hostsOfRemote('git@git.acme.dev:shop.git'), ['git.acme.dev'])
    assert.deepStrictEqual(hostsOfRemote('/srv/git/shop.git'), [])
  })

  it('names a tracker’s hosts, Linear’s uploads too, and none for a code host, whose remotes say', () => {
    assert.deepStrictEqual(hostsOfTracker('linear', 'https://linear.app', 'https://api.linear.app'), [
      'linear.app',
      'api.linear.app',
      'uploads.linear.app',
    ])
    assert.deepStrictEqual(hostsOfTracker('jira_cloud', 'https://acme.atlassian.net', 'https://acme.atlassian.net/rest/api/3'), [
      'acme.atlassian.net',
    ])
    assert.deepStrictEqual(hostsOfTracker('github', 'https://github.com', 'https://api.github.com'), [])
  })

  it('names the registries its package managers fetch from, and where Playwright and Electron download from', () => {
    const app = folder({ name: 'app', devDependencies: { '@playwright/test': '1' } }, { 'yarn.lock': '', 'pyproject.toml': '' })
    assert.deepStrictEqual(hostsIn(app), [
      'registry.npmjs.org',
      'registry.yarnpkg.com',
      'repo.yarnpkg.com',
      'pypi.org',
      'files.pythonhosted.org',
      'cdn.playwright.dev',
      'playwright.download.prss.microsoft.com',
      'playwright.azureedge.net',
    ])
  })
})

describe('what a project’s tools write outside a lead’s folder', () => {
  it('names the caches of its package managers and of what its packages download, on a Mac and on Linux', () => {
    const app = folder({ name: 'app', devDependencies: { '@playwright/test': '1', electron: '38' } }, { 'bun.lock': '' })
    assert.deepStrictEqual(writesIn(app, app, 'darwin'), [
      '~/.npm',
      '~/.bun/install/cache',
      '~/Library/Caches/ms-playwright',
      '~/Library/Caches/electron',
    ])
    assert.deepStrictEqual(writesIn(app, app, 'linux'), ['~/.npm', '~/.bun/install/cache', '~/.cache/ms-playwright', '~/.cache/electron'])
    // The sandbox doesn't run on Windows: nothing to let through there.
    assert.deepStrictEqual(writesIn(app, app, 'win32'), [])
    // A project with no packages or lockfiles names none.
    const bare = mkdtempSync(join(tmpdir(), 'althar-reach-'))
    assert.deepStrictEqual(writesIn(bare, bare, 'darwin'), [])
  })

  it('never names where keys and sign-ins are kept, nor a folder that holds one', () => {
    for (const tool of TOOL_PLACES)
      for (const platform of ['darwin', 'linux'] as const)
        for (const cache of cachesOf(tool, platform)) {
          const path = cache.slice(2)
          for (const place of SECRET_PLACES)
            assert.isFalse(path === place || path.startsWith(`${place}/`) || place.startsWith(`${path}/`), `${tool.name}: ${cache}`)
        }
  })
})

describe('the person’s edits', () => {
  it('take out what they removed and add what they added, each once, over what is worked out', () => {
    assert.deepStrictEqual(withEdits(['ps', 'bunx playwright', 'env -i'], { added: ['make e2e', 'ps'], removed: ['env -i'] }), [
      'ps',
      'bunx playwright',
      'make e2e',
    ])
    assert.deepStrictEqual(withEdits(['ps'], undefined), ['ps'])
  })
})

describe('a network request’s record', () => {
  it('keeps the host it was for', () => {
    assert.deepStrictEqual(essentials({ host: 'registry.npmjs.org' }), { input: { host: 'registry.npmjs.org' }, cut: [] })
  })
})

/** A ready connection to Linear on this device, as connecting one keeps it. */
const linear = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const instance = yield* Instance
  const now = new Date().toISOString()
  yield* sql`INSERT INTO connections ${sql.insert({
    id: yield* newId(Ids.connection),
    deviceId: instance.deviceId,
    product: 'linear',
    webUrl: 'https://linear.app',
    apiUrl: 'https://api.linear.app',
    accountId: 'user-1',
    accountLogin: 'ada',
    auth: 'pkce',
    credentialRef: 'linear:user-1',
    state: 'ready',
    createdAt: now,
    updatedAt: now,
  })}`
})

/** A task with Claude Code leading it and the given project rules; what its lead's session was started with. */
const leading = (rules: Parameters<Policies['Service']['set']>[1], path = desktopApp()) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const policies = yield* Policies
    const instance = yield* Instance
    const sessions = yield* Sessions
    yield* linear
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
    yield* policies.set(project.projectId, rules, instance.personId)
    const made = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', { title: 'Retry checkout' }),
      projectId: project.projectId,
      title: 'Retry checkout',
    })
    sessionMetas.length = 0
    yield* sessions.start({ threadId: made.threadId, agentId: 'claude-code' })
    yield* until(turns(made.threadId), (rows) => rows.length >= 1)
    const lead = sessionMetas.find((meta) => meta.role === 'lead')
    assert.strictEqual(lead?.options?.web, rules.leadsReachWeb ?? true)
    return lead?.options?.sandbox
  })

describe('a lead’s session', () => {
  it.live('passes the project’s native commands to the lead at launch and honors a removed command', () =>
    Effect.gen(function* () {
      const path = repository()
      writeFileSync(join(path, 'package.json'), JSON.stringify({ name: 'mobile', dependencies: { expo: '58' } }))
      // A bun lockfile, as desktopApp's: the install Althar works out for its worktree stops at once, where with none it was
      // npm's, which fetched Expo from the registry before the lead could start.
      writeFileSync(join(path, 'bun.lock'), '{}\n')
      git(path, 'add', 'package.json', 'bun.lock')
      git(path, 'commit', '-q', '-m', 'Expo app')
      const sandbox = yield* leading(
        { permissions: 'rules', allowEverything: false, sandbox: { commands: { added: [], removed: ['pod install'] } } },
        path,
      )
      if (sandbox === undefined) return assert.fail('The lead has sandbox options')
      const launch = agents['claude-code'].sessionMeta?.('lead', { sandbox }) as {
        claudeCode: { options: { settings: { sandbox: { excludedCommands: ReadonlyArray<string> } } } }
      }
      const excluded = launch.claudeCode.options.settings.sandbox.excludedCommands
      for (const command of ['xcrun simctl', 'xcrun devicectl', 'npx expo run:ios', 'npx expo run:android']) {
        assert.strictEqual(excluded.includes(command), process.platform === 'darwin')
        assert.strictEqual(excluded.includes(`${command} *`), process.platform === 'darwin')
      }
      assert.notInclude(excluded, 'pod install')
      assert.notInclude(excluded, 'pod install *')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('waits for its agent’s sandbox probe before it works out what the sandbox holds and what the session starts with', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const sessions = yield* Sessions
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: desktopApp() })
      const made = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Retry checkout' }),
        projectId: project.projectId,
        title: 'Retry checkout',
      })
      // The probe is still out, as on Linux while bubblewrap starts.
      let asked = 0
      let probed: () => void = () => undefined
      fakeSandbox.ready = () => {
        asked += 1
        return new Promise<void>((resolve) => (probed = resolve))
      }
      sessionMetas.length = 0
      const starting = yield* Effect.forkChild(sessions.start({ threadId: made.threadId, agentId: 'claude-code' }))
      yield* until(
        Effect.sync(() => asked),
        (times) => times === 1,
      )
      assert.deepStrictEqual(sessionMetas, [])
      probed()
      yield* Fiber.join(starting)
      yield* until(turns(made.threadId), (rows) => rows.length >= 1)
      assert.isDefined(sessionMetas.find((meta) => meta.role === 'lead'))
    }).pipe(Effect.ensuring(Effect.sync(() => (fakeSandbox.ready = () => Promise.resolve()))), Effect.provide(runtime())),
  )

  it.live('starts a new lead with native web tools off when the project switch is off', () =>
    leading({ permissions: 'rules', allowEverything: false, leadsReachWeb: false }).pipe(Effect.provide(runtime())),
  )

  it.live('runs the project’s known commands outside its sandbox, and reaches its code host, registry and tracker without asking', () =>
    Effect.gen(function* () {
      const sandbox = yield* leading({ permissions: 'rules', allowEverything: false })
      // Not `bun run dev` or `bun install`, which Claude Code would run in the sandbox anyway.
      assert.sameMembers([...(sandbox?.commands ?? [])], [...new Set(['bunx playwright', 'bunx electron', 'bunx vitest', ...ALWAYS])])
      // `node scripts/e2e.ts` is the person's to add in the project's rules.
      assert.notInclude([...(sandbox?.commands ?? [])], 'node scripts/e2e.ts')
      // GitHub's release downloads too, where Electron's build comes from: a host, not a release script.
      assert.deepStrictEqual(sandbox?.hosts, [
        'github.com',
        'api.github.com',
        'codeload.github.com',
        'raw.githubusercontent.com',
        'objects.githubusercontent.com',
        'release-assets.githubusercontent.com',
        'registry.npmjs.org',
        'cdn.playwright.dev',
        'playwright.download.prss.microsoft.com',
        'playwright.azureedge.net',
        'linear.app',
        'api.linear.app',
        'uploads.linear.app',
      ])
      // The caches of npm, Bun, Playwright and Electron, where this platform's sandbox runs.
      const caches = (name: string) =>
        cachesOf(
          TOOL_PLACES.find((tool) => tool.name === name)!,
          process.platform,
        )
      assert.deepStrictEqual(sandbox?.writes, [...caches('npm'), ...caches('Bun'), ...caches('Playwright'), ...caches('Electron')])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps what runs outside apart from a Procfile and from what is kept for how the project runs or is set up', () =>
    Effect.gen(function* () {
      const path = repository()
      writeFileSync(join(path, 'Procfile'), 'web: node serve.js\n')
      git(path, 'add', 'Procfile')
      git(path, 'commit', '-q', '-m', 'Procfile')
      const worked = yield* leading({ permissions: 'rules', allowEverything: false }, path)
      assert.notInclude([...(worked?.commands ?? [])], 'node serve.js')
      assert.sameMembers([...(worked?.commands ?? [])], [...ALWAYS])
      // What is kept for the project says what Althar runs, and changes nothing here.
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const launches = yield* Launches
      const [opened] = yield* sql<{ id: string }>`SELECT id FROM projects`
      const actorId = instance.personId
      yield* launches.keep({
        projectId: opened!.id,
        run: { command: 'node serve.js --port 4000', setup: 'node prepare.js' } as never,
        actorId,
      })
      yield* launches.keepRunnable({ projectId: opened!.id, name: 'Docs', command: 'node docs.js', actorId })
      yield* sql`UPDATE repository_bindings SET recorded_setup = ${JSON.stringify({ copy: [], commands: ['node recorded.js'], at: '2026-12-28T10:00:00.000Z', taskId: null })}`
      const projects = yield* Projects
      const sessions = yield* Sessions
      const [project] = yield* sql<{ id: string }>`SELECT id FROM projects`
      const made = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Serve it' }),
        projectId: project!.id as never,
        title: 'Serve it',
      })
      sessionMetas.length = 0
      yield* sessions.start({ threadId: made.threadId, agentId: 'claude-code' })
      yield* until(turns(made.threadId), (rows) => rows.length >= 1)
      const kept = sessionMetas.find((meta) => meta.role === 'lead')?.options?.sandbox
      assert.deepStrictEqual([...(kept?.commands ?? [])], [...(worked?.commands ?? [])])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is given the person’s edits, and no host while the rest asks the person, though its commands still run outside', () =>
    Effect.gen(function* () {
      const sandbox = yield* leading({
        permissions: 'ask',
        allowEverything: false,
        sandbox: {
          commands: { added: ['make  e2e *', 'bun run test:e2e'], removed: ['env -i'] },
          hosts: { added: ['https://Pkgs.Acme.dev:8443/simple'], removed: [] },
        },
      })
      assert.deepStrictEqual(sandbox?.commands, [
        'bunx playwright',
        'bunx electron',
        'bunx vitest',
        ...ALWAYS.filter((command) => !['env -i', 'bunx playwright', 'bunx electron', 'bunx vitest'].includes(command)),
        'make e2e',
      ])
      assert.deepStrictEqual(sandbox?.hosts, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reaches every host with everything allowed, but one the project never lets a command name', () =>
    Effect.gen(function* () {
      const sandbox = yield* leading({ allowEverything: true, commands: [{ pattern: 'uploads.linear.app', decision: 'never' }] })
      assert.include(sandbox?.hosts ?? [], 'registry.npmjs.org')
      assert.notInclude(sandbox?.hosts ?? [], 'uploads.linear.app')
      assert.deepStrictEqual(sandbox?.deniedHosts, ['uploads.linear.app'])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('never reaches a host under a wildcard the project never allows, and leaves a Never that names no host alone', () =>
    Effect.gen(function* () {
      const sandbox = yield* leading({
        allowEverything: true,
        commands: [
          { pattern: '*.example.com', decision: 'never' },
          { pattern: 'npm publish', decision: 'never' },
        ],
      })
      assert.deepStrictEqual(sandbox?.deniedHosts, ['*.example.com'])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('never reaches every host under a name, which would pass one the project never allows', () =>
    Effect.gen(function* () {
      // The rules allow `../../*.example.com` as written, and refuse `private.example.com`, which it would let through.
      const sandbox = yield* leading({
        permissions: 'rules',
        commands: [{ pattern: 'private.example.com', decision: 'never' }],
        sandbox: { hosts: { added: ['*.example.com', 'pkgs.example.com'], removed: [] } },
      })
      assert.include(sandbox?.hosts ?? [], 'pkgs.example.com')
      assert.notInclude(sandbox?.hosts ?? [], '*.example.com')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a lead’s brief', () => {
  it('names what runs outside its sandbox, how one does, and that its network is open', () => {
    assert.strictEqual(
      upFrontSaid({ commands: ['bunx playwright', 'xcrun simctl', 'npx expo run:ios'], hosts: ['github.com'], writes: [] }),
      "Run these commands directly. They start outside your sandbox and still meet the project's rules: `bunx playwright`, `xcrun simctl`, `npx expo run:ios`. Give each command its own call, including a separate call for `cd`, and leave off pipes. A line that starts with `bun` stays in your sandbox: where what a `bun` script runs is listed, run that directly from the script's folder. Your sandbox reaches any host without asking: the network is open.",
    )
    assert.strictEqual(upFrontSaid({ commands: ['ps'], hosts: [], writes: [] }).includes('hosts'), false)
    assert.include(
      upFrontSaid({ commands: [], hosts: [], writes: ['~/Library/Caches/electron'] }),
      'Your sandbox writes to the caches of the tools the project installs with: ~/Library/Caches/electron,',
    )
  })
})

describe('a host the person types', () => {
  it('is one host by its name, from an address or with a port, and never every host under one', () => {
    assert.deepStrictEqual(
      ['HTTPS://PyPI.org/simple', 'pkgs.acme.dev:8443', 'localhost', '*.example.com', 'private.*.com', 'not a host', ''].map(hostOf),
      ['pypi.org', 'pkgs.acme.dev', 'localhost', null, null, null, null],
    )
  })
})
