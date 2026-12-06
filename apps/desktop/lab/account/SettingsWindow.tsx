import { useState } from 'react'

import { PlanGauge, ProjectTabs, SignInEnds } from '@althar/ui/chrome'
import { HalftoneMark, Icon, ProjectInk } from '@althar/ui/foundations'
import { IconButton, Spinner } from '@althar/ui/primitives'
import {
  AboutHeader,
  EmptyState,
  NotificationSettings,
  type NotifyChoices,
  SettingList,
  SettingsLayout,
  SettingsNav,
  type SettingsSection,
} from '@althar/ui/setup'

import { DEFAULT_PREFERENCES, type AppPreferences } from '../../src/main/preferences/appPreferences'
import { QuickCards } from '../../src/renderer/features/settings/QuickCards'
import { GROUPS, type Section, sectionText } from '../../src/renderer/features/settings/setting/sections'
import { text } from '../../src/renderer/features/settings/setting/text'
import { CLAUDE_PLENTY, CODEX_PLENTY } from '../../../../packages/ui/src/fixtures/home/plan'
import { type AccountModel, unchosen } from './account'
import { Avatar } from './Avatar'
import { DeleteAccount, DeleteDialog, DeletionBanner } from './DeleteAccount'
import { ProfileHead, ProfileHero, ProfileRows } from './ProfileRows'
import { SignInHero, SignInOffer } from './SignInOffer'
import { ThisComputer, WaysIn } from './WaysIn'
import { UnlinkDialog, YourComputers } from './YourComputers'
import { words } from './words'
import s from './lab.module.css'

/*
 * Althar's Settings tab as the app draws it (the window's bar with the Settings tab, the quick cards, the sections down
 * the side, the open one on its sheet), with your account placed three ways:
 *
 * A · A group of its own: "Your account" as a titled group at the top of the side list, Profile and Signing in.
 * B · Your card on top: who you are, a card above everything on the side; it opens one page with the whole account.
 * C · Beside About: one quiet section in the last group, the profile read with Edit profile….
 */

export type Direction = 'a' | 'b' | 'c'

export type AccountSection = 'profile' | 'signing-in' | 'sign-in' | 'account'
export type Open = Section | AccountSection

const signedIn = (model: AccountModel) => model.state.phase === 'in'

/** Where the account opens in each direction, as it stands. */
export const accountHome = (d: Direction, model: AccountModel): Open => (d === 'a' ? (signedIn(model) ? 'profile' : 'sign-in') : 'account')

/** An account section that no longer is (signed out under Profile, say) gives way to the one that is. */
export const fit = (d: Direction, open: Open, model: AccountModel): Open => {
  const accountOpen = open === 'profile' || open === 'signing-in' || open === 'sign-in' || open === 'account'
  if (!accountOpen) return open
  if (d !== 'a') return 'account'
  if (signedIn(model)) return open === 'sign-in' || open === 'account' ? 'profile' : open
  return 'sign-in'
}

const navItem = (id: Section): SettingsSection<Open> => ({ id, title: sectionText[id].title, icon: sectionText[id].icon })

/* ---- the window --------------------------------------------------------------- */

const TABS = [
  { id: 'meridian', name: 'Meridian', seed: 'meridian', ink: ProjectInk.Teal, running: true, yours: 1 },
  { id: 'halyard', name: 'Halyard', seed: 'halyard', ink: ProjectInk.Clay, running: true, yours: 0 },
  { id: 'tessera', name: 'Tessera', seed: 'tessera', ink: ProjectInk.Moss, running: false, yours: 0 },
]

export function SettingsWindow({
  d,
  model,
  open,
  onOpen,
}: {
  d: Direction
  model: AccountModel
  open: Open
  onOpen: (open: Open) => void
}) {
  const shown = fit(d, open, model)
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
              onSignIn={() => {
                onOpen(accountHome(d, model))
                model.signIn()
              }}
            />
            <IconButton icon="gear" label={text.gear} size="small" />
          </>
        }
      />
      <div className={s.screen}>
        <DeletionBanner model={model} />
        <Settings d={d} model={model} open={shown} onOpen={onOpen} />
      </div>
      <DeleteDialog model={model} />
      <UnlinkDialog model={model} />
    </div>
  )
}

/* ---- the page ----------------------------------------------------------------- */

const titleOf = (open: Open) =>
  open === 'profile'
    ? words.profile
    : open === 'signing-in'
      ? words.signingIn
      : open === 'sign-in' || open === 'account'
        ? words.yourAccount
        : sectionText[open].title

function Settings({ d, model, open, onOpen }: { d: Direction; model: AccountModel; open: Open; onOpen: (open: Open) => void }) {
  const preferences = usePreferencesHere()
  const { person } = model.state
  const inside = signedIn(model)
  const althar = GROUPS.map((group) => group.map(navItem))
  const groups =
    d === 'a'
      ? [
          {
            title: words.yourAccount,
            ...(inside ? { note: `@${person.handle}` } : {}),
            sections: inside
              ? [
                  { id: 'profile' as const, title: words.profile, icon: 'person' as const },
                  { id: 'signing-in' as const, title: words.signingIn, icon: 'key' as const },
                ]
              : [{ id: 'sign-in' as const, title: words.signIn, icon: 'person' as const }],
          },
          ...althar,
        ]
      : d === 'c'
        ? [
            ...althar.slice(0, -1),
            [{ id: 'account' as const, title: words.yourAccount, icon: 'person' as const }, ...althar[althar.length - 1]!],
          ]
        : althar
  return (
    <SettingsLayout
      section={open}
      title={titleOf(open)}
      side={
        <>
          {d === 'b' && <AccountCard model={model} current={open === 'account'} onOpen={() => onOpen('account')} />}
          <QuickCards side preferences={preferences} sounds={['Glass', 'Ping']} onSection={(section) => onOpen(section)} />
          <SettingsNav<Open> label={text.settings} groups={groups} value={open} onChange={onOpen} />
        </>
      }
    >
      <SectionBody d={d} model={model} open={open} />
    </SettingsLayout>
  )
}

function SectionBody({ d, model, open }: { d: Direction; model: AccountModel; open: Open }) {
  switch (open) {
    case 'profile':
      return (
        <>
          <ProfileRows model={model} />
          <DeleteAccount model={model} />
        </>
      )
    case 'signing-in':
      return (
        <>
          <WaysIn model={model} />
          <ThisComputer model={model} />
        </>
      )
    case 'sign-in':
      return <SignInOffer model={model} />
    case 'account':
      if (!signedIn(model)) return d === 'b' ? <SignInHero model={model} /> : <SignInOffer model={model} />
      return d === 'c' ? (
        <>
          <ProfileHead model={model} />
          <WaysIn model={model} />
          <ThisComputer model={model} />
          <DeleteAccount model={model} />
        </>
      ) : (
        <>
          <ProfileHero model={model} />
          <WaysIn model={model} />
          <YourComputers model={model} />
          <DeleteAccount model={model} />
        </>
      )
    case 'notifications':
      return <Notifications />
    case 'about':
      return <AboutHeader version="0.11.2" website="https://althar.ai" onReport={() => {}} onCheck={() => {}} />
    default:
      return (
        <EmptyState
          icon={sectionText[open].icon}
          title="Not drawn in this lab"
          line="Your account’s sections are, at the top of the side or wherever the direction puts them."
          variant="flush"
        />
      )
  }
}

/* ---- B: your card, on top of the side ---------------------------------------------- */

/** Who you are, above everything on the side: pressed, the account's page. Signed out, the way in. */
function AccountCard({ model, current, onOpen }: { model: AccountModel; current: boolean; onOpen: () => void }) {
  const { person, phase, outReason } = model.state
  // Signed out without choosing to, the card keeps who it was, says so, and has the dot of something to do.
  const was = phase !== 'in' && unchosen(outReason)
  const known = phase === 'in' || was
  // Waiting on the browser is said on the card only away from the page that says it already.
  const waiting = phase === 'code' && !current
  const line = phase === 'in' ? `@${person.handle}` : waiting ? null : was ? words.signedOutCard : 'Or make an account'
  return (
    <button
      type="button"
      className={[s.card, current && s.cardOpen].filter(Boolean).join(' ')}
      aria-current={current ? 'page' : undefined}
      onClick={onOpen}
    >
      {known ? (
        <Avatar person={person} size={36} {...(was ? { className: s.cardWas } : {})} />
      ) : (
        <span className={s.cardMark} aria-hidden="true">
          <HalftoneMark size={20} rise={false} />
        </span>
      )}
      <span className={s.cardWords}>
        <span className={s.cardName} title={known ? person.name : undefined}>
          {known ? person.name : words.offerTitle}
        </span>
        <span className={s.cardLine} title={line ?? undefined}>
          {line ?? (
            <span className={s.cardWaiting}>
              <Spinner size="small" /> {words.waiting}
            </span>
          )}
        </span>
      </span>
      {was && phase === 'out' ? (
        <>
          <span className={s.cardDot} aria-hidden="true" />
          <span className={s.hidden}>, {words.signInAgain}</span>
        </>
      ) : (
        <Icon name="chevron" size={12} className={s.cardGo} />
      )}
    </button>
  )
}

/**
 * Signed out without choosing to, wherever the window is: the bar's one line for a sign-in that ended, as an agent's
 * has, saying why, with Sign in again, which opens the account and starts it; it can be put aside.
 */
function SignedOutLine({ model, onSignIn }: { model: AccountModel; onSignIn: () => void }) {
  const { phase, outReason, noticeAside } = model.state
  if (phase !== 'out' || !unchosen(outReason) || noticeAside) return null
  return (
    <SignInEnds
      whose="Althar"
      onSignIn={onSignIn}
      onDismiss={model.putNoticeAside}
      text={{ ended: () => words.barWhy[outReason], endedShort: words.barShort, signIn: words.signInAgain }}
    />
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

function Notifications() {
  const [value, setValue] = useState<NotifyChoices>({ calls: true, ready: true, stopped: false, badge: true })
  return (
    <SettingList>
      <NotificationSettings value={value} onChange={(key, on) => setValue((was) => ({ ...was, [key]: on }))} />
    </SettingList>
  )
}
