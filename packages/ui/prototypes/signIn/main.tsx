import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '../../src/styles/global.css'

import { StrictMode, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'

import { ProjectTabs } from '../../src/chrome/ProjectTabs/ProjectTabs'
import { TitleBar } from '../../src/chrome/TitleBar/TitleBar'
import { FIRST_RUN } from '../../src/fixtures/setup/setup'
import { Brand } from '../../src/foundations/brands/brands'
import { HalftoneMark } from '../../src/foundations/HalftoneMark/HalftoneMark'
import { Light } from '../../src/foundations/Light/Light'
import { ProjectInk } from '../../src/foundations/ProjectMark/drawing'
import { Button } from '../../src/primitives/Button/Button'
import { IconButton } from '../../src/primitives/IconButton/IconButton'
import { Connections, type ServiceOption } from '../../src/setup/Connections/Connections'
import { CrashReportsLine, SettingGroup } from '../../src/setup/Preferences/Preferences'
import type { RepositoryChoice } from '../../src/setup/RepositoryPick/RepositoryPick'
import { SettingsLayout } from '../../src/setup/SettingsLayout/SettingsLayout'
import { SettingsNav, type SettingsSection } from '../../src/setup/SettingsNav/SettingsNav'
import { Welcome, type WelcomeProps, type WelcomeStep, welcomeText } from '../../src/screens/Welcome/Welcome'
import w from '../../src/screens/Welcome/Welcome.module.css'
import s from './lab.module.css'
import { AccountChoices } from './AccountChoices'
import { Benefits } from './Benefits'
import { BrowserPeek } from './BrowserPeek'
import { CodePanel } from './CodePanel'
import { DoorTiles } from './DoorTiles'
import { OfferRow } from './OfferRow'
import { PersonRow } from './PersonRow'
import { CODE, NEXT_CODE, type SignIn, words } from './signIn'

/*
 * Signing in to Althar on its first run, placed four ways, on the real welcome and the real Settings: A before
 * anything, B first in the setup, C last, D only in Settings. Each shows the offer, the code waiting on the browser,
 * the code run out, and signed in, light and dark. Keys: A to D the directions, 0 from the start, 1 to 4 the states,
 * Y the browser confirms, T light or dark.
 */

type Dir = 'A' | 'B' | 'C' | 'D'
type At = 'start' | 'offer' | 'code' | 'ranOut' | 'signedIn'
type Phase = 'door' | 'welcome' | 'app'

const DIRS: ReadonlyArray<{ key: Dir; name: string; note: string }> = [
  {
    key: 'A',
    name: 'Before anything',
    note: 'The very first screen, before the tour. Someone their team invited signs in before making anything, so they never make a local copy of a shared project. Everyone else is asked before they know what Althar is.',
  },
  {
    key: 'B',
    name: 'First in the setup',
    note: 'After the tour, before the agents, as the cloud’s user flows draw it. The tour has said what Althar is, and the account is one setup step among the others. One more step before the first project.',
  },
  {
    key: 'C',
    name: 'Last in the setup',
    note: 'After the first project, before it opens. Nothing stands between someone and their first project, and Open never waits on the browser. Someone invited may already have made a project their team has.',
  },
  {
    key: 'D',
    name: 'Only in Settings',
    note: 'No step in the welcome: Your account heads Settings’ list. Nobody is asked anything. Few will find it unless they look, or something they reach for needs an account.',
  },
]

const ATS: ReadonlyArray<{ key: string; at: At; name: string }> = [
  { key: '0', at: 'start', name: 'Start' },
  { key: '1', at: 'offer', name: 'Choice' },
  { key: '2', at: 'code', name: 'Code shown' },
  { key: '3', at: 'ranOut', name: 'Ran out' },
  { key: '4', at: 'signedIn', name: 'Signed in' },
]

const FOUND: RepositoryChoice[] = [
  { id: 'meridian', name: 'meridian', where: '~/Projects/meridian', facts: 'main · 2 h ago' },
  { id: 'meridian-web', name: 'meridian-web', where: '~/Projects/meridian-web', facts: 'checkout-v2 · yesterday' },
  { id: 'dotfiles', name: 'dotfiles', where: '~/code/dotfiles', facts: 'main · in August' },
]
const HOSTS: ServiceOption[] = [
  { id: 'github', name: 'GitHub', brand: Brand.GitHub, what: 'Pull requests' },
  { id: 'gitlab', name: 'GitLab', brand: Brand.GitLab, what: 'Pull requests', selfHosted: true },
  { id: 'bitbucket', name: 'Bitbucket', brand: Brand.Bitbucket, what: 'Pull requests' },
]
const TRACKERS: ServiceOption[] = [
  { id: 'linear', name: 'Linear', brand: Brand.Linear, what: 'Issues', workspaces: true },
  { id: 'jira', name: 'Jira', brand: Brand.Jira, what: 'Issues', selfHosted: true },
  { id: 'trello', name: 'Trello', brand: Brand.Trello, what: 'Issues' },
]
const noop = () => undefined

interface Lab {
  dir: Dir
  phase: Phase
  step: WelcomeStep
  signIn: SignIn
  made: boolean
  picked: readonly string[]
  name: string | null
  choice: 'local' | 'account'
  dark: boolean
  section: string
}

const signInAt = (at: At): SignIn =>
  at === 'code'
    ? { kind: 'code', code: CODE, left: 600 }
    : at === 'ranOut'
      ? { kind: 'ranOut', code: CODE }
      : at === 'signedIn'
        ? { kind: 'signedIn' }
        : { kind: 'offer' }

/** Where a direction stands at a state: the account's screen in its place, or the very start. */
const jump = (dir: Dir, at: At, was: Lab): Lab => {
  const base = {
    ...was,
    dir,
    signIn: signInAt(at),
    choice: at === 'offer' || at === 'start' ? 'local' : 'account',
    section: 'account',
  } as Lab
  const fresh = { made: false, picked: [] as readonly string[], name: null }
  if (at === 'start') return { ...base, ...fresh, phase: dir === 'A' ? 'door' : 'welcome', step: 'projects' }
  switch (dir) {
    case 'A':
      return { ...base, ...fresh, phase: 'door', step: 'projects' }
    case 'B':
      return { ...base, ...fresh, phase: 'welcome', step: 'account' }
    case 'C':
      return { ...base, phase: 'welcome', step: 'account', made: true, picked: ['meridian'], name: null }
    case 'D':
      return { ...base, phase: 'app' }
  }
}

const fromAddress = (): Lab => {
  const q = new URLSearchParams(location.search)
  const dir = (DIRS.find((one) => one.key === q.get('dir')?.toUpperCase())?.key ?? 'A') as Dir
  const at = (ATS.find((one) => one.at === q.get('at'))?.at ?? 'start') as At
  const empty: Lab = {
    dir,
    phase: 'door',
    step: 'projects',
    signIn: { kind: 'offer' },
    made: false,
    picked: [],
    name: null,
    choice: 'local',
    dark: q.get('theme') === 'dark',
    section: 'account',
  }
  return jump(dir, at, empty)
}

const atOf = (lab: Lab): At | null => {
  const k = lab.signIn.kind
  return k === 'code' ? 'code' : k === 'ranOut' ? 'ranOut' : k === 'signedIn' ? 'signedIn' : null
}

function LabPage() {
  const [lab, setLab] = useState(fromAddress)
  // ?still: nothing moves, for pictures of it.
  const [still] = useState(() => new URLSearchParams(location.search).has('still'))
  const set = (next: Partial<Lab>) => setLab((was) => ({ ...was, ...next }))
  const dir = DIRS.find((one) => one.key === lab.dir) ?? DIRS[0]!

  // The page's address keeps where it is, so a picture of it can be asked for again.
  useEffect(() => {
    document.documentElement.dataset.theme = lab.dark ? 'dark' : 'light'
    const at = atOf(lab) ?? (lab.phase === 'door' || lab.step === 'account' || lab.phase === 'app' ? 'offer' : 'start')
    const q = new URLSearchParams({ dir: lab.dir, at, ...(lab.dark ? { theme: 'dark' } : {}), ...(still ? { still: '' } : {}) })
    history.replaceState(null, '', `?${q}`)
  }, [lab, still])

  // The code runs down while it waits; at nothing, it has run out.
  const waiting = lab.signIn.kind === 'code'
  useEffect(() => {
    if (!waiting) return
    const tick = window.setInterval(
      () =>
        setLab((was) =>
          was.signIn.kind !== 'code'
            ? was
            : was.signIn.left <= 1
              ? { ...was, signIn: { kind: 'ranOut', code: was.signIn.code } }
              : { ...was, signIn: { ...was.signIn, left: was.signIn.left - 1 } },
        ),
      1000,
    )
    return () => window.clearInterval(tick)
  }, [waiting])

  const start = () => set({ signIn: { kind: 'code', code: CODE, left: 600 } })
  const renew = () => set({ signIn: { kind: 'code', code: NEXT_CODE, left: 600 } })
  const cancel = () => set({ signIn: { kind: 'offer' } })
  const confirm = () => setLab((was) => (was.signIn.kind === 'code' ? { ...was, signIn: { kind: 'signedIn' } } : was))
  const ways = { onReopen: noop, onCancel: cancel, onNew: renew }

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey) return
      if (event.target instanceof HTMLElement && event.target.closest('input, textarea, select, [contenteditable="true"]')) return
      const k = event.key.toUpperCase()
      const nextDir = DIRS.find((one) => one.key === k)
      const nextAt = ATS.find((one) => one.key === k)
      if (nextDir !== undefined) setLab((was) => jump(nextDir.key, atOf(was) ?? 'offer', was))
      else if (nextAt !== undefined) setLab((was) => jump(was.dir, nextAt.at, was))
      else if (k === 'Y') confirm()
      else if (k === 'T') setLab((was) => ({ ...was, dark: !was.dark }))
    }
    addEventListener('keydown', onKey)
    return () => removeEventListener('keydown', onKey)
  }, [])

  const projectName = lab.name ?? FOUND.find((r) => r.id === lab.picked[0])?.name ?? ''

  // Where each direction puts the account in the welcome: first in the setup, or last; A and D have no step for it.
  const account = ((): Pick<WelcomeProps, 'account' | 'text'> => {
    const next = () => set({ step: 'agents' })
    const st = lab.signIn
    if (lab.dir === 'B') {
      if (st.kind === 'offer')
        return {
          account: {
            at: 'setup',
            content: (
              <>
                <Benefits />
                <AccountChoices value={lab.choice} onChange={(choice) => set({ choice })} />
              </>
            ),
            main: lab.choice === 'local' ? { label: welcomeText.agents.go, act: next } : { label: words.signInShort, act: start },
          },
          text: { account: { ...welcomeText.account, title: words.more, line: `${words.why} ${words.stays}` } },
        }
      if (st.kind === 'signedIn')
        return {
          account: { at: 'setup', content: <PersonRow large />, main: { label: welcomeText.agents.go, act: next } },
          text: { account: { ...welcomeText.account, title: words.signedIn, line: words.signedInLine } },
        }
      return {
        account: {
          at: 'setup',
          content: (
            <div className={s.codeWithPeek}>
              <CodePanel state={st} {...ways} />
              {st.kind === 'code' && <BrowserPeek code={st.code} />}
            </div>
          ),
          main: { label: words.without, act: next, quiet: true },
        },
        text: { account: { ...welcomeText.account, title: words.finish, line: words.finishLine } },
      }
    }
    if (lab.dir === 'C') {
      const named = projectName === '' ? 'Your project' : projectName
      return {
        account: {
          at: 'last',
          content: (
            <>
              {st.kind === 'offer' && <Benefits />}
              <OfferRow state={st} onSignIn={start} {...ways} />
            </>
          ),
        },
        text: {
          account: {
            ...welcomeText.account,
            ...(st.kind === 'signedIn'
              ? { title: words.signedIn, line: words.signedInLine }
              : { title: words.more, line: `${words.why} ${named} stays on this computer either way.` }),
          },
        },
      }
    }
    return {}
  })()

  return (
    <div className={still ? `${s.lab} ${s.still}` : s.lab}>
      <div className={s.window}>
        {lab.phase === 'door' && (
          <>
            <TitleBar lights="drawn" className={s.over}>
              {null}
            </TitleBar>
            <Door
              state={lab.signIn}
              onLocal={() => set({ phase: 'welcome', step: 'projects', signIn: { kind: 'offer' } })}
              onSignIn={start}
              onContinue={() => set({ phase: 'welcome', step: 'projects' })}
              {...ways}
            />
          </>
        )}
        {lab.phase === 'welcome' && (
          <>
            <TitleBar lights="drawn" className={s.over}>
              {null}
            </TitleBar>
            <Welcome
              still={still}
              step={lab.step}
              onStepChange={(step) => set({ step })}
              runtimes={FIRST_RUN}
              repositories={FOUND}
              picked={lab.picked}
              onPick={(id) =>
                setLab((was) => ({ ...was, picked: was.picked.includes(id) ? was.picked.filter((x) => x !== id) : [...was.picked, id] }))
              }
              onAdd={noop}
              onDrop={noop}
              name={projectName}
              onNameChange={(name) => set({ name })}
              onCreate={() => set({ made: true })}
              made={lab.made}
              hosts={
                <Connections
                  label="Code hosts"
                  services={HOSTS}
                  connections={[]}
                  onConnect={noop}
                  onSignInAgain={noop}
                  onDisconnect={noop}
                />
              }
              trackers={
                <Connections
                  label="Trackers"
                  services={TRACKERS}
                  connections={[]}
                  onConnect={noop}
                  onSignInAgain={noop}
                  onDisconnect={noop}
                />
              }
              onSignIn={noop}
              onInstall={noop}
              onOpen={() => set({ phase: 'app', section: 'account' })}
              foot={<CrashReportsLine on onChange={noop} />}
              {...account}
            />
          </>
        )}
        {lab.phase === 'app' && (
          <AppWindow
            state={lab.signIn}
            section={lab.section}
            onSection={(section) => set({ section })}
            onSignIn={start}
            onSignOut={cancel}
            {...ways}
          />
        )}
      </div>

      <nav className={s.switcher} aria-label="Directions">
        <p className={s.note}>
          <strong>
            {dir.key} · {dir.name}.
          </strong>{' '}
          {dir.note}
        </p>
        <div className={s.groups}>
          <span className={s.group}>
            {DIRS.map((one) => (
              <button
                key={one.key}
                type="button"
                aria-pressed={one.key === lab.dir}
                onClick={() => setLab((was) => jump(one.key, atOf(was) ?? 'offer', was))}
              >
                <kbd>{one.key}</kbd> {one.name}
              </button>
            ))}
          </span>
          <span className={s.group}>
            {ATS.map((one) => (
              <button
                key={one.key}
                type="button"
                aria-pressed={one.at === 'start' ? false : (atOf(lab) ?? 'offer') === one.at}
                onClick={() => setLab((was) => jump(was.dir, one.at, was))}
              >
                <kbd>{one.key}</kbd> {one.name}
              </button>
            ))}
          </span>
          <span className={s.group}>
            <button type="button" disabled={lab.signIn.kind !== 'code'} onClick={confirm}>
              <kbd>Y</kbd> Browser confirms
            </button>
            <button type="button" aria-pressed={lab.dark} onClick={() => set({ dark: !lab.dark })}>
              <kbd>T</kbd> {lab.dark ? 'Dark' : 'Light'}
            </button>
          </span>
        </div>
      </nav>
    </div>
  )
}

/**
 * A: the door, before the welcome. One small card on the welcome's own light, a tile for each way, neither the lesser;
 * signing in turns it to the code, and signed in, the welcome goes on.
 */
function Door({
  state,
  onLocal,
  onSignIn,
  onContinue,
  onReopen,
  onCancel,
  onNew,
}: {
  state: SignIn
  onLocal: () => void
  onSignIn: () => void
  onContinue: () => void
  onReopen: () => void
  onCancel: () => void
  onNew: () => void
}) {
  if (state.kind === 'offer')
    return (
      <div className={w.welcome}>
        <div className={w.field} aria-hidden="true">
          <Light height={0.5} motion="drift" />
        </div>
        <section className={`${s.door} ${s.doorWide}`} aria-labelledby="door-title">
          <div className={s.doorMain}>
            <HalftoneMark size={40} rise={false} />
            <div className={s.doorWords}>
              <h1 id="door-title" className={s.doorTitle}>
                Welcome to Althar
              </h1>
              <p className={s.doorLine}>Use it on this computer, free and with no account. Or sign in for more.</p>
            </div>
            <DoorTiles onLocal={onLocal} onSignIn={onSignIn} stacked />
          </div>
          <div className={s.doorWhy}>
            <p className={s.doorWhyTitle}>With an Althar account</p>
            <Benefits layout="grid" />
          </div>
        </section>
      </div>
    )
  const title = state.kind === 'signedIn' ? words.signedIn : words.finish
  const line = state.kind === 'signedIn' ? words.signedInLine : words.finishLine
  return (
    <div className={w.welcome}>
      <div className={w.field} aria-hidden="true">
        <Light height={0.5} motion="drift" />
      </div>
      <section className={`${s.door} ${state.kind === 'signedIn' ? '' : s.doorMid}`} aria-labelledby="door-title">
        <HalftoneMark size={40} rise={false} />
        <div key={state.kind} className={s.doorBody}>
          <div className={s.doorWords}>
            <h1 id="door-title" className={s.doorTitle}>
              {title}
            </h1>
            <p className={s.doorLine}>{line}</p>
          </div>
          {(state.kind === 'code' || state.kind === 'ranOut') && (
            <>
              <div className={s.codeWithPeek}>
                <CodePanel state={state} onReopen={onReopen} onCancel={onCancel} onNew={onNew} />
                {state.kind === 'code' && <BrowserPeek code={state.code} />}
              </div>
              <p className={s.doorAside}>
                <button type="button" className={s.textButton} onClick={onLocal}>
                  {words.local} instead
                </button>
              </p>
            </>
          )}
          {state.kind === 'signedIn' && (
            <>
              <PersonRow large />
              <div className={s.doorFoot}>
                <Button variant="signal" onClick={onContinue}>
                  {welcomeText.agents.go}
                </Button>
              </div>
            </>
          )}
        </div>
      </section>
    </div>
  )
}

const SECTIONS: ReadonlyArray<ReadonlyArray<SettingsSection<string>>> = [
  [
    { id: 'agents', title: 'Agents', icon: 'agents' },
    { id: 'mcp-servers', title: 'MCP servers', icon: 'plug' },
    { id: 'skills', title: 'Skills', icon: 'knowledge' },
    { id: 'code-hosts', title: 'Code hosts and trackers', icon: 'branch' },
  ],
  [
    { id: 'tasks', title: 'Tasks', icon: 'work' },
    { id: 'pull-requests', title: 'Pull requests', icon: 'pr' },
    { id: 'computers', title: 'Computers', icon: 'worker' },
    { id: 'this-mac', title: 'Work on this Mac', icon: 'load' },
    { id: 'notifications', title: 'Notifications', icon: 'bell' },
    { id: 'appearance', title: 'Appearance', icon: 'image' },
    { id: 'editor-and-browser', title: 'Editor and browser', icon: 'file' },
  ],
  [{ id: 'about', title: 'About Althar', icon: 'down' }],
]

/**
 * D, and where every direction ends: the window once the welcome is done, Settings open on Your account, at the top
 * of their list as the cloud's account settings put it. Signed out, it offers the sign-in in place.
 */
function AppWindow({
  state,
  section,
  onSection,
  onSignIn,
  onSignOut,
  onReopen,
  onCancel,
  onNew,
}: {
  state: SignIn
  section: string
  onSection: (id: string) => void
  onSignIn: () => void
  onSignOut: () => void
  onReopen: () => void
  onCancel: () => void
  onNew: () => void
}) {
  const signedIn = state.kind === 'signedIn'
  const groups = [[{ id: 'account', title: signedIn ? 'Your account' : 'Sign in', icon: 'session' as const }], ...SECTIONS]
  const open = groups.flat().find((one) => one.id === section)
  return (
    <div className={s.app}>
      <ProjectTabs
        lights="drawn"
        tabs={[{ id: 'meridian', name: 'meridian', seed: 'meridian', ink: ProjectInk.Teal, running: false, yours: 0 }]}
        current={null}
        onSelect={noop}
        onClose={noop}
        settings={{ current: true, onSelect: noop, onClose: noop }}
        end={<IconButton icon="gear" label="Settings" kbd="⌘," size="small" />}
      />
      <div className={s.appBody}>
        <SettingsLayout
          section={section}
          title={section === 'account' ? 'Your account' : (open?.title ?? '')}
          {...(section === 'account' ? { lede: `${words.why} ${words.stays}` } : { lede: 'Not drawn in this prototype.' })}
          side={<SettingsNav label="Settings" groups={groups} value={section} onChange={onSection} />}
        >
          {section === 'account' && (
            <div className={s.settingsAccount}>
              <OfferRow state={state} onSignIn={onSignIn} onSignOut={onSignOut} onReopen={onReopen} onCancel={onCancel} onNew={onNew} />
              {signedIn && <p className={s.settingsLine}>{words.signedInLine}</p>}
              {state.kind === 'offer' && (
                <SettingGroup title="What an account brings" className={s.settingsWhy}>
                  <Benefits />
                </SettingGroup>
              )}
            </div>
          )}
        </SettingsLayout>
      </div>
    </div>
  )
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <LabPage />
  </StrictMode>,
)
