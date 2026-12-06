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
import type { RuntimeEntry } from '../../src/setup/Runtimes/Runtimes'
import { SettingsLayout } from '../../src/setup/SettingsLayout/SettingsLayout'
import { SettingsNav, type SettingsSection } from '../../src/setup/SettingsNav/SettingsNav'
import { Welcome, type WelcomeStep, welcomeText } from '../../src/screens/Welcome/Welcome'
import w from '../../src/screens/Welcome/Welcome.module.css'
import s from './lab.module.css'
import { Benefits } from './Benefits'
import { BrowserPeek } from './BrowserPeek'
import { CodePanel } from './CodePanel'
import { DoorTiles } from './DoorTiles'
import { InvitePanel } from './InvitePanel'
import { OfferRow } from './OfferRow'
import { PersonRow } from './PersonRow'
import { RelaySwitch } from './RelaySwitch'
import { CODE, INVITE, NEXT_CODE, PERSON, type SignIn, words } from './signIn'

/*
 * Signing in to Althar on its first run, as direction A: the very first screen, before the welcome's tour, with the
 * two ways in and why to sign in beside them. Opened from an invitation, it is the team's door instead. Signed in,
 * the relay is on at once, free; the welcome goes on as it is; and whoever stayed on this computer finds the same
 * sign-in later, in Settings. Keys: F first time, I invited; 0 from the start, 1 to 5 its states; Y the browser
 * confirms; W a narrow window; T light or dark.
 */

type Who = 'new' | 'invited'
type At = 'start' | 'door' | 'code' | 'ranOut' | 'signedIn' | 'later'
type Phase = 'door' | 'welcome' | 'app'

const WHOS: ReadonlyArray<{ key: string; who: Who; name: string; note: string }> = [
  {
    key: 'F',
    who: 'new',
    name: 'First time',
    note: 'The very first screen, before the tour: the two ways in, and why to sign in beside them. Signed in, the relay is on at once; whoever stays on this computer signs in later, in Settings (5).',
  },
  {
    key: 'I',
    who: 'invited',
    name: 'Invited',
    note: 'Opened from an invitation to a team: joining comes first, and the team’s projects take the place of why to sign in. Staying on this computer still stands beside it. Where A is strongest: nobody invited makes a project their team already has.',
  },
]

const ATS: ReadonlyArray<{ key: string; at: At; name: string }> = [
  { key: '0', at: 'start', name: 'Start' },
  { key: '1', at: 'door', name: 'The door' },
  { key: '2', at: 'code', name: 'Code shown' },
  { key: '3', at: 'ranOut', name: 'Ran out' },
  { key: '4', at: 'signedIn', name: 'Signed in' },
  { key: '5', at: 'later', name: 'Later, in Settings' },
]

const FOUND: RepositoryChoice[] = [
  { id: 'kestrel-api', name: 'kestrel-api', where: '~/Projects/kestrel-api', facts: 'main · 2 h ago' },
  { id: 'kestrel-web', name: 'kestrel-web', where: '~/Projects/kestrel-web', facts: 'checkout-v2 · yesterday' },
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
/** The kit's first run, signed in as this prototype's person. */
const AGENTS: RuntimeEntry[] = FIRST_RUN.map((one) =>
  'account' in one && one.account !== undefined ? { ...one, account: one.account.replace(/you@[a-z.]+/, PERSON.email) } : one,
)

interface Lab {
  who: Who
  phase: Phase
  step: WelcomeStep
  signIn: SignIn
  made: boolean
  picked: readonly string[]
  name: string | null
  relay: boolean
  section: string
  dark: boolean
  narrow: boolean
}

const signInAt = (at: At): SignIn =>
  at === 'code'
    ? { kind: 'code', code: CODE, left: 600 }
    : at === 'ranOut'
      ? { kind: 'ranOut', code: CODE }
      : at === 'signedIn'
        ? { kind: 'signedIn' }
        : { kind: 'offer' }

/** Where the door stands at a state; the start goes back to before anything, and later is Settings once the welcome is done. */
const jump = (at: At, was: Lab): Lab => ({
  ...was,
  phase: at === 'later' ? 'app' : 'door',
  step: 'projects',
  signIn: signInAt(at),
  made: false,
  picked: [],
  name: null,
  relay: true,
  section: 'account',
})

const atOf = (lab: Lab): At => {
  if (lab.phase === 'app') return lab.signIn.kind === 'offer' ? 'later' : lab.signIn.kind === 'signedIn' ? 'signedIn' : 'later'
  if (lab.phase === 'welcome') return 'start'
  const k = lab.signIn.kind
  return k === 'code' ? 'code' : k === 'ranOut' ? 'ranOut' : k === 'signedIn' ? 'signedIn' : 'door'
}

const fromAddress = (): Lab => {
  const q = new URLSearchParams(location.search)
  const at = (ATS.find((one) => one.at === q.get('at'))?.at ?? 'door') as At
  const lab: Lab = {
    who: q.get('who') === 'invited' ? 'invited' : 'new',
    phase: 'door',
    step: 'projects',
    signIn: { kind: 'offer' },
    made: false,
    picked: [],
    name: null,
    relay: true,
    section: 'account',
    dark: q.get('theme') === 'dark',
    narrow: q.has('narrow'),
  }
  return jump(at, lab)
}

function LabPage() {
  const [lab, setLab] = useState(fromAddress)
  // ?still: nothing moves, for pictures of it.
  const [still] = useState(() => new URLSearchParams(location.search).has('still'))
  const set = (next: Partial<Lab>) => setLab((was) => ({ ...was, ...next }))
  const who = WHOS.find((one) => one.who === lab.who) ?? WHOS[0]!

  // The page's address keeps where it is, so a picture of it can be asked for again.
  useEffect(() => {
    document.documentElement.dataset.theme = lab.dark ? 'dark' : 'light'
    const q = new URLSearchParams({
      at: atOf(lab),
      ...(lab.who === 'invited' ? { who: 'invited' } : {}),
      ...(lab.dark ? { theme: 'dark' } : {}),
      ...(lab.narrow ? { narrow: '' } : {}),
      ...(still ? { still: '' } : {}),
    })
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
  const confirm = () => setLab((was) => (was.signIn.kind === 'code' ? { ...was, signIn: { kind: 'signedIn' }, relay: true } : was))
  const ways = { onReopen: noop, onCancel: cancel, onNew: renew }

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey) return
      if (event.target instanceof HTMLElement && event.target.closest('input, textarea, select, [contenteditable="true"]')) return
      const k = event.key.toUpperCase()
      const nextWho = WHOS.find((one) => one.key === k)
      const nextAt = ATS.find((one) => one.key === k)
      if (nextWho !== undefined) setLab((was) => ({ ...jump(atOf(was) === 'start' ? 'door' : atOf(was), was), who: nextWho.who }))
      else if (nextAt !== undefined) setLab((was) => jump(nextAt.at, was))
      else if (k === 'Y') confirm()
      else if (k === 'W') setLab((was) => ({ ...was, narrow: !was.narrow }))
      else if (k === 'T') setLab((was) => ({ ...was, dark: !was.dark }))
    }
    addEventListener('keydown', onKey)
    return () => removeEventListener('keydown', onKey)
  }, [])

  const projectName = lab.name ?? FOUND.find((r) => r.id === lab.picked[0])?.name ?? ''

  return (
    <div className={still ? `${s.lab} ${s.still}` : s.lab}>
      <div className={s.stage}>
        <div className={lab.narrow ? `${s.window} ${s.narrowWindow}` : s.window}>
          {lab.phase === 'door' && (
            <>
              <TitleBar lights="drawn" className={s.over}>
                {null}
              </TitleBar>
              <Door
                who={lab.who}
                state={lab.signIn}
                relay={lab.relay}
                onRelay={(relay) => set({ relay })}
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
                runtimes={AGENTS}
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
              />
            </>
          )}
          {lab.phase === 'app' && (
            <AppWindow
              state={lab.signIn}
              relay={lab.relay}
              onRelay={(relay) => set({ relay })}
              section={lab.section}
              onSection={(section) => set({ section })}
              onSignIn={start}
              onSignOut={cancel}
              {...ways}
            />
          )}
        </div>
      </div>

      <nav className={s.switcher} aria-label="States">
        <p className={s.note}>
          <strong>A · {who.name}.</strong> {who.note}
        </p>
        <div className={s.groups}>
          <span className={s.group}>
            {WHOS.map((one) => (
              <button
                key={one.key}
                type="button"
                aria-pressed={one.who === lab.who}
                onClick={() => setLab((was) => ({ ...jump(atOf(was) === 'start' ? 'door' : atOf(was), was), who: one.who }))}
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
                aria-pressed={one.at !== 'start' && atOf(lab) === one.at}
                onClick={() => setLab((was) => jump(one.at, was))}
              >
                <kbd>{one.key}</kbd> {one.name}
              </button>
            ))}
          </span>
          <span className={s.group}>
            <button type="button" disabled={lab.signIn.kind !== 'code'} onClick={confirm}>
              <kbd>Y</kbd> Browser confirms
            </button>
            <button type="button" aria-pressed={lab.narrow} onClick={() => set({ narrow: !lab.narrow })}>
              <kbd>W</kbd> Narrow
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
 * The door, before the welcome: on the welcome's own light, the two ways in, and beside them why to sign in, or, opened
 * from an invitation, the team. Signing in turns it to the code with the browser's page beside it; signed in, the relay
 * is on at once and the welcome goes on.
 */
function Door({
  who,
  state,
  relay,
  onRelay,
  onLocal,
  onSignIn,
  onContinue,
  onReopen,
  onCancel,
  onNew,
}: {
  who: Who
  state: SignIn
  relay: boolean
  onRelay: (on: boolean) => void
  onLocal: () => void
  onSignIn: () => void
  onContinue: () => void
  onReopen: () => void
  onCancel: () => void
  onNew: () => void
}) {
  const invited = who === 'invited'
  if (state.kind === 'offer')
    return (
      <div className={`${w.welcome} ${s.doorPage}`}>
        <div className={w.field} aria-hidden="true">
          <Light height={0.5} motion="drift" />
        </div>
        <section className={`${s.door} ${s.doorWide}`} aria-labelledby="door-title">
          <div className={s.doorMain}>
            <HalftoneMark size={40} rise={false} />
            <div className={s.doorWords}>
              <h1 id="door-title" className={s.doorTitle}>
                {invited ? `Join ${INVITE.team}` : 'Welcome to Althar'}
              </h1>
              <p className={s.doorLine}>
                {invited
                  ? `${INVITE.from} invited you to work in its projects on Althar.`
                  : 'Use it on this computer, free and with no account. Or sign in for more.'}
              </p>
            </div>
            <DoorTiles onLocal={onLocal} onSignIn={onSignIn} invited={invited} />
          </div>
          <div className={s.doorWhy}>
            {invited ? (
              <InvitePanel />
            ) : (
              <>
                <p className={s.doorWhyTitle}>With an Althar account</p>
                <Benefits layout="grid" />
              </>
            )}
          </div>
        </section>
      </div>
    )
  const title = state.kind === 'signedIn' ? (invited ? `You’ve joined ${INVITE.team}` : words.signedIn) : words.finish
  const line =
    state.kind === 'signedIn'
      ? invited
        ? 'Its projects open once setup is done. Nothing on this computer was uploaded.'
        : words.signedInLine
      : words.finishLine
  return (
    <div className={`${w.welcome} ${s.doorPage}`}>
      <div className={w.field} aria-hidden="true">
        <Light height={0.5} motion="drift" />
      </div>
      <section className={`${s.door} ${s.doorMid}`} aria-labelledby="door-title">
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
              <RelaySwitch on={relay} onChange={onRelay} />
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
 * Later, once the welcome is done: Settings open on Your account, at the top of their list as the cloud's account
 * settings put it. Signed out, the same sign-in and why, in place; signed in, who, and the relay.
 */
function AppWindow({
  state,
  relay,
  onRelay,
  section,
  onSection,
  onSignIn,
  onSignOut,
  onReopen,
  onCancel,
  onNew,
}: {
  state: SignIn
  relay: boolean
  onRelay: (on: boolean) => void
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
        tabs={[{ id: 'kestrel-api', name: 'kestrel-api', seed: 'kestrel-api', ink: ProjectInk.Teal, running: false, yours: 0 }]}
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
              {signedIn && <RelaySwitch on={relay} onChange={onRelay} />}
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
