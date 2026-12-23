import { describe, expect, it, vi } from 'vitest'

import {
  commandGroupOf,
  commandGroups,
  domainOf,
  groupOfTyped,
  ownerOf,
  programOf,
  siteGroups,
} from '../../../../src/renderer/features/rules/sandboxGroups'

/* The sandbox's two lists, grouped by what each entry is for, the same way every time. */

describe('a command', () => {
  const cases: ReadonlyArray<readonly [string, string]> = [
    // a project's own list, as Althar gathers one
    ['playwright', 'Tests'],
    ['vitest', 'Tests'],
    ['jest', 'Tests'],
    ['vp test', 'Tests'],
    ['bunx vp test run', 'Tests'],
    ['bunx vp test run --coverage', 'Tests'],
    ['bunx vp test bench --run', 'Tests'],
    ['bunx vp test run --config vite.agents.config.ts', 'Tests'],
    ['node scripts/e2e.ts', 'Tests'],
    ['npm run test', 'Tests'],
    ['electron', 'Servers and apps'],
    ['node dist/althar.js', 'Servers and apps'],
    ['node dist/althar-host.js', 'Servers and apps'],
    ['node relay/main.ts', 'Servers and apps'],
    ['bunx wrangler dev', 'Servers and apps'],
    ['vp dev', 'Servers and apps'],
    ['vite', 'Servers and apps'],
    ['next dev', 'Servers and apps'],
    ['next start', 'Servers and apps'],
    ['astro dev', 'Servers and apps'],
    ['nuxt dev', 'Servers and apps'],
    ['storybook dev', 'Servers and apps'],
    ['webpack serve', 'Servers and apps'],
    ['react-scripts start', 'Servers and apps'],
    ['docker', 'Servers and apps'],
    ['docker-compose', 'Servers and apps'],
    ['npm run dev', 'Servers and apps'],
    ['npm run start', 'Servers and apps'],
    ['$HOME/.cargo/bin/cargo run -- migrate', 'Servers and apps'],
    ['$HOME/.cargo/bin/cargo run -- serve', 'Servers and apps'],
    ['cargo fetch', 'Builds and packages'],
    ['xcrun simctl', 'Apple and Android'],
    ['xcrun devicectl', 'Apple and Android'],
    ['xcrun xctrace', 'Apple and Android'],
    ['xcodebuild', 'Apple and Android'],
    ['pod install', 'Apple and Android'],
    ['bundle exec pod install', 'Apple and Android'],
    ['emulator', 'Apple and Android'],
    ['gradle', 'Apple and Android'],
    ['./gradlew', 'Apple and Android'],
    ['expo run:ios', 'Apple and Android'],
    ['expo run:android', 'Apple and Android'],
    ['bunx expo start --dev-client', 'Apple and Android'],
    ['npx expo prebuild -p ios', 'Apple and Android'],
    ['security find-identity -v -p codesigning', 'Apple and Android'],
    ['git submodule', 'Git'],
    ['git submodule update --init', 'Git'],
    ['rm -rf vendor/althar', 'This computer'],
    ['ps', 'This computer'],
    ['env -i', 'This computer'],
    ['open', 'This computer'],
    ['osascript', 'This computer'],
    // what a person may add
    ['CI=1 NODE_ENV=test vitest run', 'Tests'],
    ['env -u HOME FOO=1 jest', 'Tests'],
    ['npx -y playwright test', 'Tests'],
    ['npx -p @playwright/test playwright install', 'Tests'],
    ['bun x vite build', 'Builds and packages'],
    ['pnpm dlx storybook dev', 'Servers and apps'],
    ['npm test', 'Tests'],
    ['yarn dev', 'Servers and apps'],
    ['npm install', 'Builds and packages'],
    ['node_modules/.bin/vitest', 'Tests'],
    ['./scripts/e2e.sh', 'Tests'],
    ['./scripts/release-build.sh', 'Builds and packages'],
    ['python3 manage.py runserver', 'Servers and apps'],
    ['deno run server.ts', 'Servers and apps'],
    ['cargo test', 'Tests'],
    ['go run ./cmd/api', 'Servers and apps'],
    ['gh pr view', 'Git'],
    ['terraform', 'Other'],
    ['my-own-tool --flag', 'Other'],
  ]
  it.each(cases)('%s goes in %s', (command, group) => expect(commandGroupOf(command)).toBe(group))

  it('is run by what is past its runners and variables', () => {
    expect(programOf('CI=1 bunx --bun vite').program).toBe('vite')
    expect(programOf('bundle exec pod install').program).toBe('pod')
    expect(programOf('env -i').program).toBe('env')
    expect(programOf('$HOME/.cargo/bin/cargo run').program).toBe('cargo')
  })
})

describe('the commands, grouped', () => {
  const commands = [
    'vitest',
    'cargo fetch',
    'xcrun simctl',
    'vite',
    'jest',
    'git submodule',
    'ps',
    'terraform',
    'bunx vp test run',
    'vp test',
  ]
  const groups = commandGroups(commands)

  it('come in one order, each group with something in it', () =>
    expect(groups.map((one) => one.name)).toEqual([
      'Tests',
      'Servers and apps',
      'Builds and packages',
      'Apple and Android',
      'Git',
      'This computer',
      'Other',
    ]))

  it('hold every command once', () => expect(groups.flatMap((one) => one.items).toSorted()).toEqual(commands.toSorted()))

  it('keep a program’s commands together, in order', () =>
    expect(groups.find((one) => one.name === 'Tests')?.items).toEqual(['jest', 'vitest', 'bunx vp test run', 'vp test']))

  it('never move the rest when one is added', () => {
    const after = commandGroups([...commands, 'npm run dev'])
    for (const group of groups)
      expect(after.find((one) => one.name === group.name)?.items.filter((item) => item !== 'npm run dev')).toEqual(group.items)
  })

  it('take a command given twice once', () => expect(commandGroups(['vite', 'vite']).flatMap((one) => one.items)).toHaveLength(1))

  it('say nothing of nothing', () => expect(commandGroups([])).toEqual([]))
})

describe('a site', () => {
  it('is its owner’s, the longest name it ends with winning', () => {
    expect(ownerOf('playwright.download.prss.microsoft.com')).toBe('Playwright')
    expect(ownerOf('login.microsoft.com')).toBeNull()
    expect(ownerOf('objects.githubusercontent.com')).toBe('GitHub')
    expect(ownerOf('notgithub.com')).toBeNull()
    expect(ownerOf('localhost')).toBe('This computer')
    expect(ownerOf('127.0.0.1')).toBe('This computer')
  })

  it('has its own domain, three names deep under a shared or a country’s ending', () => {
    expect(domainOf('api.example.com')).toBe('example.com')
    expect(domainOf('shop.example.co.uk')).toBe('example.co.uk')
    expect(domainOf('me.github.io')).toBe('me.github.io')
    expect(domainOf('docs.my-app.vercel.app')).toBe('my-app.vercel.app')
    expect(domainOf('*.example.com')).toBe('example.com')
    expect(domainOf('10.0.0.4')).toBe('10.0.0.4')
  })
})

describe('the sites, grouped', () => {
  const hosts = [
    'github.com',
    'api.github.com',
    'raw.githubusercontent.com',
    'registry.npmjs.org',
    'cdn.playwright.dev',
    'playwright.download.prss.microsoft.com',
    'playwright.azureedge.net',
    'api.example.com',
    'cdn.example.com',
    'lonely.dev',
    'localhost',
  ]
  const groups = siteGroups(hosts)

  it('go by owner, then by a domain with several, the computer’s own and Other last', () =>
    expect(groups.map((one) => one.name)).toEqual(['example.com', 'GitHub', 'npm', 'Playwright', 'This computer', 'Other']))

  it('keep a domain’s sites together, its own first', () =>
    expect(groups.find((one) => one.name === 'GitHub')?.items).toEqual(['github.com', 'api.github.com', 'raw.githubusercontent.com']))

  it('hold every site once', () => expect(groups.flatMap((one) => one.items).toSorted()).toEqual(hosts.toSorted()))

  it('put a lone unknown site in Other', () => expect(groups.at(-1)?.items).toEqual(['lonely.dev']))
})

describe('where a typed entry goes', () => {
  it('names a command’s group, and a site’s as it would stand among the rest', () => {
    expect(groupOfTyped('commands', 'npx vitest', [])).toBe('Tests')
    // A second site of one domain makes it a group of its own.
    expect(groupOfTyped('hosts', 'cdn.example.com', ['api.example.com'])).toBe('example.com')
    expect(groupOfTyped('hosts', 'cdn.example.com', [])).toBe('Other')
  })
})

describe.each([
  ['darwin', 'This Mac'],
  ['win32', 'This PC'],
  ['linux', 'This computer'],
])('what acts on the computer itself, on %s', (platform, said) => {
  it(`is headed ${said}, its commands and its sites alike`, async () => {
    vi.resetModules()
    vi.doMock('../../../../src/renderer/shared/words/device', async (importOriginal) => {
      const actual = await importOriginal<typeof import('../../../../src/renderer/shared/words/device')>()
      return { ...actual, platform, device: actual.deviceWords(platform) }
    })
    const grouped = await import('../../../../src/renderer/features/rules/sandboxGroups')
    const heads = (groups: ReadonlyArray<{ readonly name: string }>) => groups.map((one) => grouped.groupName(one.name))
    expect(heads(grouped.commandGroups(['ps', 'env -i']))).toEqual([said])
    expect(heads(grouped.siteGroups(['localhost', '127.0.0.1']))).toEqual([said])
    vi.doUnmock('../../../../src/renderer/shared/words/device')
  })
})
