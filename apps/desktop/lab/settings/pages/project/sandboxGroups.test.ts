// node --test lab/settings/pages/project/sandboxGroups.test.ts
import assert from 'node:assert/strict'
import { describe, it } from 'node:test'

import { commandGroupOf, commandGroups, domainOf, ownerOf, programOf, siteGroups } from './sandboxGroups.ts'

void describe('a command', () => {
  const cases: ReadonlyArray<readonly [string, string]> = [
    // the lab's own list, as a project gathers one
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
    ['rm -rf vendor/althar', 'This Mac'],
    ['ps', 'This Mac'],
    ['env -i', 'This Mac'],
    ['open', 'This Mac'],
    ['osascript', 'This Mac'],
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
  for (const [command, group] of cases) void it(`${command} goes in ${group}`, () => assert.equal(commandGroupOf(command), group))

  void it('is run by what is past its runners and variables', () => {
    assert.equal(programOf('CI=1 bunx --bun vite').program, 'vite')
    assert.equal(programOf('bundle exec pod install').program, 'pod')
    assert.equal(programOf('env -i').program, 'env')
    assert.equal(programOf('$HOME/.cargo/bin/cargo run').program, 'cargo')
  })
})

void describe('the commands, grouped', () => {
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

  void it('come in one order, each group with something in it', () =>
    assert.deepEqual(
      groups.map((one) => one.name),
      ['Tests', 'Servers and apps', 'Builds and packages', 'Apple and Android', 'Git', 'This Mac', 'Other'],
    ))

  void it('hold every command once', () => assert.deepEqual(groups.flatMap((one) => one.items).toSorted(), commands.toSorted()))

  void it('keep a program’s commands together, in order', () =>
    assert.deepEqual(groups.find((one) => one.name === 'Tests')?.items, ['jest', 'vitest', 'bunx vp test run', 'vp test']))

  void it('never move the rest when one is added', () => {
    const after = commandGroups([...commands, 'npm run dev'])
    for (const group of groups)
      assert.deepEqual(
        after.find((one) => one.name === group.name)?.items.filter((item) => item !== 'npm run dev'),
        group.items,
      )
  })

  void it('take a command given twice once', () => assert.equal(commandGroups(['vite', 'vite']).flatMap((one) => one.items).length, 1))

  void it('say nothing of nothing', () => assert.deepEqual(commandGroups([]), []))
})

void describe('a site', () => {
  void it('is its owner’s, the longest name it ends with winning', () => {
    assert.equal(ownerOf('playwright.download.prss.microsoft.com'), 'Playwright')
    assert.equal(ownerOf('login.microsoft.com'), null)
    assert.equal(ownerOf('objects.githubusercontent.com'), 'GitHub')
    assert.equal(ownerOf('notgithub.com'), null)
    assert.equal(ownerOf('localhost'), 'This Mac')
    assert.equal(ownerOf('127.0.0.1'), 'This Mac')
  })

  void it('has its own domain, three names deep under a shared or a country’s ending', () => {
    assert.equal(domainOf('api.example.com'), 'example.com')
    assert.equal(domainOf('shop.example.co.uk'), 'example.co.uk')
    assert.equal(domainOf('me.github.io'), 'me.github.io')
    assert.equal(domainOf('docs.my-app.vercel.app'), 'my-app.vercel.app')
    assert.equal(domainOf('*.example.com'), 'example.com')
    assert.equal(domainOf('10.0.0.4'), '10.0.0.4')
  })
})

void describe('the sites, grouped', () => {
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

  void it('go by owner, then by a domain with several, This Mac and Other last', () =>
    assert.deepEqual(
      groups.map((one) => one.name),
      ['example.com', 'GitHub', 'npm', 'Playwright', 'This Mac', 'Other'],
    ))

  void it('keep a domain’s sites together, its own first', () =>
    assert.deepEqual(groups.find((one) => one.name === 'GitHub')?.items, ['github.com', 'api.github.com', 'raw.githubusercontent.com']))

  void it('hold every site once', () => assert.deepEqual(groups.flatMap((one) => one.items).toSorted(), hosts.toSorted()))

  void it('put a lone unknown site in Other', () => assert.deepEqual(groups.at(-1)?.items, ['lonely.dev']))
})
