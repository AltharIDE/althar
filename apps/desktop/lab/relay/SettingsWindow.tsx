import { useEffect, useState } from 'react'

import { PlanGauge, ProjectTabs } from '@althar/ui/chrome'
import { Icon, ProjectInk } from '@althar/ui/foundations'
import { Button, IconButton } from '@althar/ui/primitives'
import {
  AboutHeader,
  Computers,
  ControlGrid,
  ControlLine,
  ControlToggle,
  EmptyState,
  KeepAwake,
  PhoneList,
  SettingGroup,
  SettingList,
  SettingsLayout,
  SettingsNav,
  type SettingsSection,
  SettingSwitch,
} from '@althar/ui/setup'

import { DEFAULT_PREFERENCES, type AppPreferences } from '../../src/main/preferences/appPreferences'
import { cardsOf, QuickCards } from '../../src/renderer/features/settings/QuickCards'
import { GROUPS, type Section, sectionText } from '../../src/renderer/features/settings/setting/sections'
import { text } from '../../src/renderer/features/settings/setting/text'
import { CLAUDE_PLENTY, CODEX_PLENTY } from '../../../../packages/ui/src/fixtures/home/plan'
import { AGENTS_IDLE, LOAD_ONE_TASK, LOAD_SLOTS } from '../../../../packages/ui/src/fixtures/home/load'
import { AccountCard, AccountPage, SignedOutLine } from './Account'
import { PairDialog } from './Pairing'
import { RelayRow } from './RelayRow'
import { PHONE, type RelayModel } from './relay'
import s from './lab.module.css'
import p from './parts.module.css'
import { words } from './words'

/*
 * Althar's Settings tab as the app draws it (the window's bar, your account's card on top as the account lab picked,
 * the quick cards, the sections down the side), with the relay's one setting placed three ways:
 *
 * A · On your account: the first thing the account brings, under who you are, above your computers.
 * B · Beside the phones: in Computers, at the head of Phones, above the phones it's for.
 * C · A quick card: one press on the side and in the bar's quick settings; its setting in Work on this Mac, over
 *     keeping this Mac awake.
 */

export type Direction = 'a' | 'b' | 'c'
export type Open = Section | 'account'

/** Where each direction keeps the relay's setting. */
export const relayHome = (d: Direction): Open => (d === 'a' ? 'account' : d === 'b' ? 'computers' : 'this-mac')

/** The relay's setting where it sits below the fold, to bring into view. */
const RELAY_PLACE = 'relay-place'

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
  pairing,
  onPairing,
}: {
  d: Direction
  model: RelayModel
  open: Open
  onOpen: (open: Open) => void
  pairing: boolean
  onPairing: (open: boolean) => void
}) {
  const [aside, setAside] = useState(false)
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
                onOpen(relayHome(d))
                model.signIn()
              }}
            />
            <IconButton icon="gear" label={text.gear} size="small" />
          </>
        }
      />
      <div className={s.screen}>
        <Settings d={d} model={model} open={open} onOpen={onOpen} onPair={() => onPairing(true)} />
      </div>
      {pairing && <PairDialog model={model} onClose={() => onPairing(false)} />}
    </div>
  )
}

function Settings({
  d,
  model,
  open,
  onOpen,
  onPair,
}: {
  d: Direction
  model: RelayModel
  open: Open
  onOpen: (open: Open) => void
  onPair: () => void
}) {
  const preferences = usePreferencesHere()
  const groups = GROUPS.map((group) => group.map(navItem))
  // Opened where the relay is kept, its setting is brought into view, as a setting another place sends you to is.
  useEffect(() => {
    if (open === relayHome(d)) document.getElementById(RELAY_PLACE)?.scrollIntoView({ block: 'center' })
  }, [d, open])
  const title = open === 'account' ? words.yourAccount : sectionText[open].title
  return (
    <SettingsLayout
      section={open}
      title={title}
      side={
        <>
          <AccountCard model={model} current={open === 'account'} onOpen={() => onOpen('account')} />
          {d === 'c' ? (
            <CardsWithRelay model={model} preferences={preferences} onOpen={onOpen} />
          ) : (
            <QuickCards side preferences={preferences} sounds={['Glass', 'Ping']} onSection={(section) => onOpen(section)} />
          )}
          <SettingsNav<Open> label={text.settings} groups={groups} value={open} onChange={onOpen} />
        </>
      }
    >
      <SectionBody d={d} model={model} open={open} onPair={onPair} preferences={preferences} />
    </SettingsLayout>
  )
}

function SectionBody({
  d,
  model,
  open,
  onPair,
  preferences,
}: {
  d: Direction
  model: RelayModel
  open: Open
  onPair: () => void
  preferences: Preferences
}) {
  const { tried, relay, account, reachedAway } = model.state
  switch (open) {
    case 'account':
      return <AccountPage model={model} relayHere={d === 'a'} />
    case 'computers':
      return (
        <>
          <Computers
            home={{ name: 'This Mac', load: LOAD_ONE_TASK, agents: AGENTS_IDLE }}
            workers={{ enabled: false, list: [] }}
            opened={null}
            onOpen={() => {}}
            onAdd={() => {}}
            onRemove={() => {}}
            slots={LOAD_SLOTS}
          />
          <SettingGroup
            {...(d === 'b' ? { id: RELAY_PLACE } : {})}
            title={words.phones}
            headingLevel={2}
            action={
              <Button size="small" variant="quiet" onClick={onPair}>
                {words.pairPhone}
              </Button>
            }
          >
            {d === 'b' && (
              <SettingList className={p.phonesRelay}>
                <RelayRow model={model} tried={false} />
              </SettingList>
            )}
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
    case 'this-mac':
      return (
        <SettingList>
          {d === 'c' && <RelayRow model={model} />}
          <KeepAwake
            on={preferences.preferences.keepAwake}
            onChange={(on) => preferences.set('keepAwake', on)}
            onBattery={preferences.preferences.awakeOnBattery}
            onBatteryChange={(on) => preferences.set('awakeOnBattery', on)}
            text={{ title: text.awakeTitle, note: text.awakeNote }}
          />
          <SettingSwitch
            title={text.loadTitle('This Mac')}
            glyph={<Icon name="load" size={15} />}
            checked={preferences.preferences.showLoad}
            onChange={(on) => preferences.set('showLoad', on)}
          />
          <SettingSwitch
            title={text.atLoginTitle}
            note={text.atLoginNote}
            glyph={<Icon name="automation" size={15} />}
            checked={preferences.preferences.openAtLogin}
            onChange={(on) => preferences.set('openAtLogin', on)}
          />
        </SettingList>
      )
    case 'about':
      return <AboutHeader version="0.11.2" website="https://althar.ai" onReport={() => {}} onCheck={() => {}} />
    default:
      return (
        <EmptyState
          icon={sectionText[open].icon}
          title="Not drawn in this lab"
          line="The relay is on your account, in Computers, or in Work on this Mac, as the direction puts it."
          variant="flush"
        />
      )
  }
}

/* ---- C: the relay as a quick card, beside keeping this Mac awake ------------------------- */

function CardsWithRelay({ model, preferences, onOpen }: { model: RelayModel; preferences: Preferences; onOpen: (open: Open) => void }) {
  const { account, why, relay } = model.state
  const line =
    account === 'code' || account === 'ranOut' ? (
      words.waiting
    ) : account === 'out' ? (
      why === 'chose' ? (
        words.cardOut
      ) : (
        <ControlLine tone="yours">{words.cardAgain}</ControlLine>
      )
    ) : relay === 'copied' ? (
      <ControlLine tone="yours">{words.cardCopied}</ControlLine>
    ) : relay === 'connecting' ? (
      words.cardConnecting
    ) : relay === 'on' ? (
      words.cardOn
    ) : (
      words.cardOff
    )
  const cards = cardsOf(preferences, ['Glass', 'Ping'])
  const all = [
    cards[0]!,
    {
      key: 'relay',
      title: words.card,
      line,
      on: account === 'in' && relay !== 'off',
      // Signed out, the circle starts the sign-in where its setting is, as the bar's Sign in again does.
      set: (on: boolean) => {
        if (account === 'in') return model.setRelay(on)
        onOpen('this-mac')
        if (account === 'out') model.signIn()
      },
      glyph: 'globe' as const,
      section: 'this-mac' as const,
    },
    ...cards.slice(1),
  ]
  return (
    <ControlGrid row={28} columns={2}>
      {all.map((card, i) => (
        <ControlToggle
          key={card.key}
          title={card.title}
          line={card.line}
          on={card.on}
          onChange={card.set}
          glyph={<Icon name={card.glyph} size={16} />}
          onOpen={() => onOpen(card.section)}
          place={{ column: [1, 3], row: [1 + i * 2, 3 + i * 2] }}
        />
      ))}
    </ControlGrid>
  )
}

/* ---- what the other sections need --------------------------------------------------- */

type Preferences = ReturnType<typeof usePreferencesHere>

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
