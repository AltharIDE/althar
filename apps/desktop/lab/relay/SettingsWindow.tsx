import { type ReactNode, useEffect, useState } from 'react'
import { createPortal } from 'react-dom'

import { PlanGauge, ProjectTabs } from '@althar/ui/chrome'
import { ProjectInk } from '@althar/ui/foundations'
import { Button, IconButton } from '@althar/ui/primitives'
import {
  AboutHeader,
  AddWorkerDialog,
  Computers,
  EmptyState,
  PhoneList,
  SettingGroup,
  SettingsLayout,
  SettingsNav,
  type SettingsSection,
} from '@althar/ui/setup'

import type { HomesHost } from '../../src/homes/homes'
import { DEFAULT_PREFERENCES, type AppPreferences } from '../../src/main/preferences/appPreferences'
import { ConnectHome } from '../../src/renderer/features/homes/ConnectHome'
import { QuickCards } from '../../src/renderer/features/settings/QuickCards'
import { GROUPS, type Section, sectionText } from '../../src/renderer/features/settings/setting/sections'
import { text } from '../../src/renderer/features/settings/setting/text'
import { CLAUDE_PLENTY, CODEX_PLENTY } from '../../../../packages/ui/src/fixtures/home/plan'
import { AGENTS_IDLE, LOAD_ONE_TASK, LOAD_SLOTS } from '../../../../packages/ui/src/fixtures/home/load'
import { AccountCard, AccountPage, SignedOutLine } from './Account'
import type { Style } from './Art'
import { PairDialog } from './Pairing'
import { ComputersBand, DialogOffer } from './RelayCard'
import { PHONE, type RelayModel } from './relay'
import s from './lab.module.css'
import { words } from './words'

/*
 * Althar's Settings tab as the app draws it (the window's bar, your account's card on top as the account lab picked,
 * the quick cards, the sections down the side). The relay's setting is a card on your account's page, drawn in the
 * direction's art; Computers opens on a band while this Mac is reached only on its Wi-Fi; and the dialogs that join
 * something to it (Pair a phone, Add a worker, Connect a home) offer it at their foot.
 *
 * A · Light: Althar's light rises in the card as it's turned on. Computers' band takes you to your account, the card lit.
 * B · Wire: this Mac, the relay and your phone drawn as Connect a home draws a connection. Computers' band acts in place.
 * C · Reach: rings of reach around this Mac's print. Computers' band acts in place, and stays, slim, once it's on.
 */

export type Direction = 'a' | 'b' | 'c'
export type Open = Section | 'account'
export type LabDialog = null | 'phone' | 'worker' | 'home'

export const styleOf = (d: Direction): Style => (d === 'a' ? 'light' : d === 'b' ? 'wire' : 'reach')

const navItem = (id: Section): SettingsSection<Open> => ({ id, title: sectionText[id].title, icon: sectionText[id].icon })

const TABS = [
  { id: 'kestrel-api', name: 'kestrel-api', seed: 'kestrel-api', ink: ProjectInk.Teal, running: true, yours: 1 },
  { id: 'kestrel-web', name: 'kestrel-web', seed: 'kestrel-web', ink: ProjectInk.Clay, running: true, yours: 0 },
  { id: 'harbor', name: 'harbor', seed: 'harbor', ink: ProjectInk.Moss, running: false, yours: 0 },
]

export function SettingsWindow({
  d,
  model,
  open,
  onOpen,
  dialog,
  onDialog,
}: {
  d: Direction
  model: RelayModel
  open: Open
  onOpen: (open: Open) => void
  dialog: LabDialog
  onDialog: (dialog: LabDialog) => void
}) {
  const [aside, setAside] = useState(false)
  // Sent to the account from Computers: its card lit for a moment.
  const [lit, setLit] = useState(0)
  useEffect(() => {
    if (lit === 0) return
    const timer = window.setTimeout(() => setLit(0), 2600)
    return () => window.clearTimeout(timer)
  }, [lit])
  const toAccount = () => {
    onOpen('account')
    setLit(Date.now())
  }
  const style = styleOf(d)
  return (
    <div className={s.window}>
      <ProjectTabs
        lights="drawn"
        tabs={TABS}
        current={null}
        yours={1}
        settings={{ current: true, onSelect: () => {}, onClose: () => {} }}
        onSelect={() => {}}
        onClose={() => {}}
        end={
          <>
            <PlanGauge agents={[CLAUDE_PLENTY, CODEX_PLENTY]} />
            <SignedOutLine
              model={model}
              aside={aside}
              onAside={() => setAside(true)}
              onSignIn={() => {
                onOpen('account')
                model.signIn()
              }}
            />
            <IconButton icon="gear" label={text.gear} size="small" />
          </>
        }
      />
      <div className={s.screen}>
        <Settings d={d} model={model} open={open} onOpen={onOpen} onDialog={onDialog} lit={lit !== 0} onAccount={toAccount} />
      </div>
      {dialog === 'phone' && <PairDialog style={style} model={model} onClose={() => onDialog(null)} />}
      {dialog === 'worker' && <WorkerDialog style={style} model={model} onClose={() => onDialog(null)} />}
      {dialog === 'home' && <HomeDialog style={style} model={model} onClose={() => onDialog(null)} />}
    </div>
  )
}

function Settings({
  d,
  model,
  open,
  onOpen,
  onDialog,
  lit,
  onAccount,
}: {
  d: Direction
  model: RelayModel
  open: Open
  onOpen: (open: Open) => void
  onDialog: (dialog: LabDialog) => void
  lit: boolean
  onAccount: () => void
}) {
  const preferences = usePreferencesHere()
  const groups = GROUPS.map((group) => group.map(navItem))
  const title = open === 'account' ? words.yourAccount : sectionText[open].title
  // Sent to the card: brought into view, as a setting another place sends you to is.
  useEffect(() => {
    if (lit) document.getElementById('relay-card')?.scrollIntoView({ block: 'center', behavior: 'smooth' })
  }, [lit])
  return (
    <SettingsLayout
      section={open}
      title={title}
      side={
        <>
          <AccountCard model={model} current={open === 'account'} onOpen={() => onOpen('account')} />
          <QuickCards side preferences={preferences} sounds={['Glass', 'Ping']} onSection={(section) => onOpen(section)} />
          <SettingsNav<Open> label={text.settings} groups={groups} value={open} onChange={onOpen} />
        </>
      }
    >
      <SectionBody d={d} model={model} open={open} onDialog={onDialog} lit={lit} onAccount={onAccount} />
    </SettingsLayout>
  )
}

function SectionBody({
  d,
  model,
  open,
  onDialog,
  lit,
  onAccount,
}: {
  d: Direction
  model: RelayModel
  open: Open
  onDialog: (dialog: LabDialog) => void
  lit: boolean
  onAccount: () => void
}) {
  const { tried, relay, account, reachedAway } = model.state
  const style = styleOf(d)
  switch (open) {
    case 'account':
      return <AccountPage model={model} style={style} lit={lit} />
    case 'computers': {
      // On, A says nothing more here: your account says it. B and C keep a slim band.
      const quiet = d === 'a' && account === 'in' && relay === 'on'
      return (
        <>
          {!quiet && <ComputersBand style={style} model={model} inPlace={d !== 'a'} onAccount={onAccount} />}
          <Computers
            home={{ name: 'This Mac', load: LOAD_ONE_TASK, agents: AGENTS_IDLE }}
            workers={{ enabled: false, list: [] }}
            opened={null}
            onOpen={() => {}}
            onAdd={() => onDialog('worker')}
            onRemove={() => {}}
            slots={LOAD_SLOTS}
          />
          <SettingGroup
            title={words.phones}
            headingLevel={2}
            action={
              <Button size="small" variant="quiet" onClick={() => onDialog('phone')}>
                {words.pairPhone}
              </Button>
            }
          >
            <PhoneList
              home="This Mac"
              phones={[
                { id: 'iphone', name: PHONE.name, paired: words.phonePaired(tried && !(account === 'in' && relay === 'on'), reachedAway) },
              ]}
              onRemove={() => {}}
            />
          </SettingGroup>
        </>
      )
    }
    case 'about':
      return <AboutHeader version="0.11.2" website="https://althar.ai" onReport={() => {}} onCheck={() => {}} />
    default:
      return (
        <EmptyState
          icon={sectionText[open].icon}
          title="Not drawn in this lab"
          line="The relay is on your account, and at the head of Computers while it’s off."
          variant="flush"
        />
      )
  }
}

/* ---- the dialogs that join something to this Mac, or a home to it ---------------------- */

/**
 * The offer, at the foot of a dialog the lab doesn't own (the kit's Add a worker, the app's Connect a home): put at the
 * end of its body once it's open, so the dialog itself is the real one, untouched.
 */
function InDialog({ children }: { children: ReactNode }) {
  const [place, setPlace] = useState<HTMLElement | null>(null)
  useEffect(() => {
    const find = () => {
      const body = document.querySelector<HTMLElement>('.ch-root[role="dialog"] [class*="Dialog-module__body"]')
      if (body === null) return false
      let holder = body.querySelector<HTMLElement>(':scope > [data-relay-offer]')
      if (holder === null) {
        holder = document.createElement('div')
        holder.dataset.relayOffer = ''
        body.append(holder)
      }
      setPlace(holder)
      return true
    }
    if (find()) return
    const timer = window.setInterval(() => find() && window.clearInterval(timer), 40)
    return () => window.clearInterval(timer)
  }, [])
  return place === null ? null : createPortal(children, place)
}

function WorkerDialog({ style, model, onClose }: { style: Style; model: RelayModel; onClose: () => void }) {
  const [way, setWay] = useState<'ssh' | 'code'>('ssh')
  const [address, setAddress] = useState('')
  return (
    <>
      <AddWorkerDialog
        home="This Mac"
        way={way}
        onWay={setWay}
        address={address}
        onAddress={setAddress}
        onAdd={() => {}}
        setup={null}
        code={null}
        onTrust={() => {}}
        onAgain={() => {}}
        onStop={() => {}}
        onClose={onClose}
      />
      <InDialog>
        <DialogOffer style={style} model={model} at="worker" />
      </InDialog>
    </>
  )
}

/** Connect a home, the app's own, on a host that answers nothing: the lab needs only its form. */
const NOWHERE = new Proxy({} as HomesHost, {
  get: (_, key) =>
    typeof key === 'string' && key.startsWith('on')
      ? () => () => {}
      : key === 'setUp' || key === 'setupAct' || key === 'pairingInfo' || key === 'pair'
        ? undefined
        : () => new Promise(() => {}),
})

function HomeDialog({ style, model, onClose }: { style: Style; model: RelayModel; onClose: () => void }) {
  return (
    <>
      <ConnectHome homes={NOWHERE} onClose={onClose} />
      <InDialog>
        <DialogOffer style={style} model={model} at="home" />
      </InDialog>
    </>
  )
}

/* ---- what the other sections need --------------------------------------------------- */

/** The quick cards' preferences, kept in the page. */
function usePreferencesHere() {
  const [preferences, setPreferences] = useState<AppPreferences>({
    ...DEFAULT_PREFERENCES,
    keepAwake: true,
    notifyCalls: true,
    notifyReady: true,
    sound: 'Glass',
  })
  return {
    preferences,
    read: true,
    failed: false,
    set: <K extends keyof AppPreferences>(key: K, value: AppPreferences[K]) => setPreferences((was) => ({ ...was, [key]: value })),
  }
}
