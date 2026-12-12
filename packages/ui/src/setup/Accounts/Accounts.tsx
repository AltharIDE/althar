import { type FormEvent, Fragment, type ReactNode, useEffect, useId, useRef, useState } from 'react'

import { Icon } from '../../foundations/Icon/Icon'
import { unreachable } from '../../foundations/vocabulary'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { useRefocus } from '../../lib/dom/refocus'
import { Button } from '../../primitives/Button/Button'
import { Field, FieldError } from '../../primitives/Field/Field'
import type { HeadingLevel } from '../../primitives/Heading/Heading'
import { IconButton } from '../../primitives/IconButton/IconButton'
import { LinkButton } from '../../primitives/LinkButton/LinkButton'
import { Menu, MenuItem, MenuSeparator } from '../../primitives/Menu/Menu'
import { Spinner } from '../../primitives/Spinner/Spinner'
import { SettingItem, SettingItems } from '../SettingParts/SettingItem'
import { SettingGroup } from '../Preferences/Preferences'
import s from './Accounts.module.css'

/*
 * An agent's accounts: each one sign-in, kept by the agent in a folder of its
 * own (ADR-012), in the order work tries them. Work runs on the first that is
 * signed in and not out of usage. A section of a settings page, a module
 * each: its place in that order as its picture, its name and who it is, and a
 * word at its end: the plan that pays, per use for a key, or what is off. One
 * signed out has its Sign in at its end; its menu, on hover, signs it in
 * again, renames it in its line, moves it up or down, pauses it, and removes
 * it. A paused one stays in its place, signed in, but work goes to it no more
 * until it is resumed: its word at the end says Paused, and nothing asks for
 * its sign-in.
 *
 * Adding one, or signing one in again, happens in the list itself: the
 * consumer runs the sign-in and passes an AccountSignIn as `signIn`, which
 * takes that account's line, or a new one's where it will land.
 */

/** Where an account's sign-in is kept. */
export type AccountPlace =
  | { kind: 'usual' }
  /** A folder Althar made for it. */
  | { kind: 'own' }
  /** A folder another tool made, or the person chose: as they'd recognise it, ~/.codex-work, and what made it. */
  | { kind: 'adopted'; folder: string; from?: string }

export type AccountState =
  | { kind: 'ready'; paid?: 'plan' | 'key' }
  | { kind: 'signedOut' }
  | { kind: 'checking' }
  /** Out of usage until `back`, a time as the person reads it. */
  | { kind: 'out'; back: string }

export interface AccountEntry {
  id: string
  name: string
  place: AccountPlace
  state: AccountState
  /** Who it is signed in as, when the agent says: you@kestrel.dev, or a key by its last characters. */
  who?: string
  /** The plan that pays for it, when the agent says: Claude Max. */
  plan?: string
  /**
   * When its sign-in ends, where the agent says, as the person reads it: Mon 09:30. Given only within its last days, and
   * said then in the signal's colour, before its plan's word; nothing is said of an end further off.
   */
  ends?: { at: string }
  /** The person paused it: no new work goes to it until they resume it. Said in place of its state, which stays as it is. */
  paused?: boolean
  /**
   * For an agent with a sign-in for each provider it reaches (OpenCode): those to say, each with how it is paid for, and
   * whether it refused work lately though the account is signed in. Said in place of the account's one word.
   */
  providers?: readonly AccountProvider[]
}

/** A provider within an agent, with a sign-in of its own: OpenCode Go on a plan, OpenCode Zen per use. */
export interface AccountProvider {
  name: string
  paid?: 'plan' | 'key'
  /** It refused work lately: its sign-in needs doing again. */
  refused?: boolean
}

/** A folder an account switcher keeps one of the agent's accounts in, not added yet. */
export interface FoundFolder {
  id: string
  /** Its name there, offered as the account's. */
  name: string
  folder: string
  from: string
}

/** A sign-in under way in the list. */
export interface AccountsSignIn {
  /** The account being signed in again, or null for a new one. */
  account: string | null
  /** Where a new one will land, as an index into the list: after the plans, before the keys. */
  at?: number
  /** The sign-in itself: an AccountSignIn. */
  node: ReactNode
}

export interface AccountsText {
  label: (agent: string) => string
  title: string
  order: string
  plan: string
  key: string
  signedOut: string
  checking: string
  out: (back: string) => string
  /** When its sign-in ends, at the latest: the date its agent gives. */
  ends: (at: string) => string
  signIn: string
  signInAgain: string
  /** What signing the usual folder's account in again does: the agent's own command, which reads the same folder, follows. */
  signInAgainUsual: (agent: string) => string
  signOut: string
  /** What signing the usual folder's account out does: the agent's own command is signed out with it. */
  signOutUsual: (agent: string) => string
  /** A provider within the agent that refused its sign-in, as the button that signs it in. */
  providerSignIn: (provider: string) => string
  /** The same, where no sign-in can start from here. */
  providerOut: (provider: string) => string
  more: (name: string) => string
  /** The end of a paused account's line. */
  paused: string
  pause: string
  /** What pausing does: where work goes instead. */
  pauseNote: string
  resume: string
  resumeNote: string
  rename: string
  up: string
  down: string
  remove: string
  /** What removing does to one in a folder Althar made, to one another tool made, and to the usual folder's. */
  removeOwn: string
  removeAdopted: string
  removeUsual: (agent: string) => string
  /** In the removed one's place, for a moment: which, and the way to take it back. */
  removed: (name: string) => string
  undo: string
  nameField: string
  emptyName: string
  add: string
  /** With none yet: what will be here, and how one gets here. */
  none: string
  noneLine: (agent: string) => string
  /** What signs the first one in, where it can start from here. */
  firstSignIn: string
}

export const accountsText: AccountsText = {
  label: (agent) => `${agent} accounts`,
  title: 'Accounts',
  order: 'Work starts at the top',
  plan: 'on a plan',
  key: 'per use',
  signedOut: 'Signed out',
  checking: 'Checking…',
  out: (back) => `until ${back}`,
  ends: (at) => `sign-in ends by ${at}`,
  signIn: 'Sign in',
  signInAgain: 'Sign in again',
  signInAgainUsual: (agent) => `${agent}'s own command switches too`,
  signOut: 'Sign out',
  signOutUsual: (agent) => `Signs out ${agent}'s own command too`,
  providerSignIn: (provider) => `${provider}: sign in again`,
  providerOut: (provider) => `${provider}: signed out`,
  more: (name) => `More for ${name}`,
  paused: 'Paused',
  pause: 'Pause',
  pauseNote: 'No new work goes to it until you resume it',
  resume: 'Resume',
  resumeNote: 'Work can go to it again',
  rename: 'Rename',
  up: 'Move up',
  down: 'Move down',
  remove: 'Remove',
  removeOwn: 'Signs out and deletes its folder',
  removeAdopted: 'Its folder stays',
  removeUsual: (agent) => `${agent}'s own sign-in stays`,
  removed: (name) => `Removed ${name}`,
  undo: 'Undo',
  nameField: 'Name',
  emptyName: 'Give it a name',
  add: 'Add an account',
  none: 'No accounts yet',
  noneLine: (agent) => `Sign in to ${agent}, and its work runs on that account.`,
  firstSignIn: 'Sign in',
}

export type AccountsProps = RootProps<
  'section',
  {
    /** The agent's name, for what the controls say. */
    agent: string
    accounts: readonly AccountEntry[]
    /** Signs a signed-out account in, or one again: the consumer starts the sign-in and passes it as `signIn`. */
    onSignIn?: (id: string) => void
    onRename?: (id: string, name: string) => void
    onMove?: (id: string, to: 'up' | 'down') => void
    /** Pauses it, or resumes it: it stays signed in and in its place, and takes no new work while paused. */
    onPause?: (id: string, paused: boolean) => void
    /** Stops using it: the usual folder's account too, whose folder and sign-in stay the agent's own. */
    onRemove?: (id: string) => void
    /** One just removed, in its place in the list (`at`) for a moment, with Undo, which takes it back. */
    removed?: { readonly name: string; readonly at: number; readonly onUndo: () => void }
    /** Signs the usual folder's account out, which stays, to sign in again; the others are removed instead. */
    onSignOut?: (id: string) => void
    /** Starts adding one. Without it, no way to add. */
    onAdd?: () => void
    /** A sign-in under way, drawn in the list. While one is, there is no way to start another. */
    signIn?: AccountsSignIn
    /** The rank of the section's name. */
    headingLevel?: HeadingLevel
    text?: Partial<AccountsText>
  }
>

/**
 * An agent's accounts, as a section of a settings page: a module each in the order work tries them, its place in that
 * order as its picture, with a sign-in drawn in place; Add an account at the section's end.
 */
export function Accounts({
  agent,
  accounts,
  onSignIn,
  onRename,
  onMove,
  onPause,
  onRemove,
  onSignOut,
  onAdd,
  signIn,
  removed,
  headingLevel = 3,
  className,
  text,
  ...rest
}: AccountsProps) {
  const t = { ...accountsText, ...text }
  // A sign-in that closes, and took focus with it, gives it back to the way to add one.
  const add = useRefocus<HTMLButtonElement>(signIn !== undefined)
  const at = signIn && signIn.account === null ? Math.min(Math.max(signIn.at ?? accounts.length, 0), accounts.length) : -1
  const sheet = (key: string) => (
    <li key={key} className={s.signing}>
      {signIn?.node}
    </li>
  )
  // The one just removed, in its place, its Undo there.
  const gone = removed === undefined ? -1 : Math.min(Math.max(removed.at, 0), accounts.length)
  const undoLine = removed && (
    <SettingItem
      key="removed"
      icon="remove"
      name={<span className={s.removed}>{t.removed(removed.name)}</span>}
      control={<LinkButton onClick={removed.onUndo}>{t.undo}</LinkButton>}
    />
  )
  const none = accounts.length === 0 && signIn === undefined && removed === undefined
  return (
    <SettingGroup
      title={t.title}
      headingLevel={headingLevel}
      className={cx(s.accounts, className)}
      {...(accounts.length > 1 ? { note: t.order } : {})}
      {...(onAdd === undefined || none
        ? {}
        : {
            action: (
              <Button ref={add} variant="quiet" size="small" icon="plus" disabled={signIn !== undefined} onClick={onAdd}>
                {t.add}
              </Button>
            ),
          })}
      {...rest}
    >
      <SettingItems label={t.label(agent)}>
        {/* None yet, and none signing in nor just removed: what will be here, and the press that signs the first one in. */}
        {none && (
          <SettingItem
            icon="agents"
            name={t.none}
            detail={t.noneLine(agent)}
            {...(onAdd === undefined
              ? {}
              : {
                  control: (
                    <Button ref={add} size="small" onClick={onAdd}>
                      {t.firstSignIn}
                    </Button>
                  ),
                })}
          />
        )}
        {accounts.map((account, index) => (
          <Fragment key={account.id}>
            {index === gone && undoLine}
            {index === at && sheet('new')}
            {signIn?.account === account.id ? (
              sheet(account.id)
            ) : (
              <Row
                account={account}
                number={index + 1 + (at !== -1 && index >= at ? 1 : 0)}
                first={index === 0}
                last={index === accounts.length - 1}
                busy={signIn !== undefined}
                agent={agent}
                t={t}
                onSignIn={onSignIn}
                onRename={onRename}
                onMove={onMove}
                onPause={onPause}
                onRemove={onRemove}
                onSignOut={onSignOut}
              />
            )}
          </Fragment>
        ))}
        {gone === accounts.length && undoLine}
        {at === accounts.length && sheet('new')}
      </SettingItems>
    </SettingGroup>
  )
}

interface RowProps extends Pick<AccountsProps, 'onSignIn' | 'onRename' | 'onMove' | 'onPause' | 'onRemove' | 'onSignOut'> {
  account: AccountEntry
  agent: string
  number: number
  first: boolean
  last: boolean
  /** A sign-in is under way elsewhere in the list: this row starts no other. */
  busy: boolean
  t: AccountsText
}

/** An account as a module: its place in the order, its name and who it is, a word at its end, and its menu on hover. */
function Row({ account, number, first, last, busy, agent, t, onSignIn, onRename, onMove, onPause, onRemove, onSignOut }: RowProps) {
  const [renaming, setRenaming] = useState(false)
  const { state, place } = account
  // Who it is when the agent says; a folder another tool made, by where it is.
  const who = account.who ?? (place.kind === 'adopted' ? [place.folder, place.from].filter(Boolean).join(' · ') : null)
  const paused = account.paused === true
  // When its sign-in ends, before who it is, where it ends soon. A paused one says only who it is: nobody is asked to sign
  // in to it.
  const detail: ReactNode =
    state.kind === 'signedOut' && !paused ? (
      <span className={s.signedOut}>{who === null ? t.signedOut : `${t.signedOut} · ${who}`}</span>
    ) : account.ends === undefined || paused ? (
      (who ?? undefined)
    ) : (
      <>
        <span className={s.ends}>{t.ends(account.ends.at)}</span>
        {who !== null && ` · ${who}`}
      </>
    )
  const canSignIn = onSignIn !== undefined && !busy
  const refused = account.providers?.some((provider) => provider.refused === true) === true
  const providers = !paused && account.providers !== undefined && account.providers.length > 0 && state.kind === 'ready' && (
    <span className={s.providers}>
      {account.providers.map((provider) =>
        provider.refused === true ? (
          canSignIn ? (
            <Button key={provider.name} size="small" onClick={() => onSignIn(account.id)}>
              {t.providerSignIn(provider.name)}
            </Button>
          ) : (
            <span key={provider.name} className={s.signedOut}>
              {t.providerOut(provider.name)}
            </span>
          )
        ) : (
          <span key={provider.name} className={s.provider}>
            {provider.name}
            {provider.paid !== undefined && <span>{provider.paid === 'plan' ? t.plan : t.key}</span>}
          </span>
        ),
      )}
    </span>
  )
  // The quiet word at its end: the plan that pays, or what is off.
  const aside = ((): ReactNode => {
    // Paused, the word says so, in place of the plan or what is off.
    if (paused)
      return (
        <span className={s.until}>
          <Icon name="pause" size={11} />
          {t.paused}
        </span>
      )
    switch (state.kind) {
      case 'ready':
        if (providers) return refused && canSignIn ? undefined : providers
        return account.plan ?? (state.paid === 'key' ? t.key : state.paid === 'plan' ? t.plan : undefined)
      case 'out':
        return (
          <span className={s.until}>
            <Icon name="clock" size={11} />
            {t.out(state.back)}
          </span>
        )
      case 'checking':
        return (
          <span className={s.until}>
            <Spinner size="small" />
            {t.checking}
          </span>
        )
      case 'signedOut':
        return undefined
      default:
        return unreachable(state)
    }
  })()
  // What is the person's to press, always shown: its sign-in, or a provider's within it.
  const control =
    state.kind === 'signedOut' && canSignIn && !paused ? (
      <Button size="small" onClick={() => onSignIn(account.id)}>
        {t.signIn}
      </Button>
    ) : providers && refused && canSignIn ? (
      providers
    ) : undefined
  const usual = place.kind === 'usual'
  // Every one may go: the usual folder's too, whose folder and sign-in stay, as the agent's own command reads them.
  const removable = onRemove !== undefined && !busy
  const again = onSignIn !== undefined && state.kind !== 'signedOut' && !busy
  // The usual folder's account signed out stays, to sign in again: its agent's own command is signed out with it.
  const signsOut = usual && onSignOut !== undefined && state.kind !== 'signedOut' && state.kind !== 'checking' && !busy
  const menu = (again || onRename || onMove || onPause || removable || signsOut) && (
    <Menu
      label={t.more(account.name)}
      align="end"
      width={260}
      // Rename takes focus into the name; anything else gives it back to the button.
      returnFocus={() => !renaming}
      trigger={<IconButton icon="more" label={t.more(account.name)} size="small" />}
    >
      {again && (
        <MenuItem icon="external" {...(usual ? { description: t.signInAgainUsual(agent) } : {})} onSelect={() => onSignIn(account.id)}>
          {t.signInAgain}
        </MenuItem>
      )}
      {onRename && (
        <MenuItem icon="pencil" onSelect={() => setRenaming(true)}>
          {t.rename}
        </MenuItem>
      )}
      {onMove && (
        <>
          <MenuItem icon="up" disabled={first} onSelect={() => onMove(account.id, 'up')}>
            {t.up}
          </MenuItem>
          <MenuItem icon="down" disabled={last} onSelect={() => onMove(account.id, 'down')}>
            {t.down}
          </MenuItem>
        </>
      )}
      {onPause && (
        <MenuItem
          icon={paused ? 'play' : 'pause'}
          description={paused ? t.resumeNote : t.pauseNote}
          onSelect={() => onPause(account.id, !paused)}
        >
          {paused ? t.resume : t.pause}
        </MenuItem>
      )}
      {(removable || signsOut) && <MenuSeparator />}
      {signsOut && (
        <MenuItem icon="remove" tone="danger" description={t.signOutUsual(agent)} onSelect={() => onSignOut(account.id)}>
          {t.signOut}
        </MenuItem>
      )}
      {removable && (
        <MenuItem
          icon="remove"
          tone="danger"
          description={usual ? t.removeUsual(agent) : place.kind === 'own' ? t.removeOwn : t.removeAdopted}
          onSelect={() => onRemove(account.id)}
        >
          {t.remove}
        </MenuItem>
      )}
    </Menu>
  )
  return (
    <SettingItem
      className={cx(state.kind === 'signedOut' && !paused && s.yours, (state.kind === 'out' || paused) && s.resting)}
      mark={
        <span className={s.place} aria-hidden="true">
          {number}
        </span>
      }
      name={
        renaming && onRename ? (
          <Rename
            name={account.name}
            t={t}
            onSave={(name) => {
              onRename(account.id, name)
              setRenaming(false)
            }}
            onCancel={() => setRenaming(false)}
          />
        ) : (
          <span title={account.name}>{account.name}</span>
        )
      }
      {...(detail === undefined ? {} : { detail })}
      {...(aside === undefined ? {} : { aside })}
      {...(menu ? { actions: menu } : {})}
      {...(control === undefined ? {} : { control })}
    />
  )
}

/* The name, edited in its own line: Return keeps it, Escape leaves it as it was. */
function Rename({ name, t, onSave, onCancel }: { name: string; t: AccountsText; onSave: (name: string) => void; onCancel: () => void }) {
  const [value, setValue] = useState(name)
  const [empty, setEmpty] = useState(false)
  const errorId = useId()
  const field = useRef<HTMLInputElement>(null)
  // Renaming starts in the field, chosen from the menu, which leaves focus there.
  useEffect(() => {
    field.current?.focus()
    field.current?.select()
  }, [])
  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (value.trim() === '') return setEmpty(true)
    onSave(value.trim())
  }
  return (
    <form className={s.rename} onSubmit={submit}>
      <Field
        aria-label={t.nameField}
        ref={field}
        value={value}
        invalid={empty}
        data-own-escape=""
        aria-describedby={empty ? errorId : undefined}
        onChange={(event) => {
          setValue(event.target.value)
          setEmpty(false)
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape') onCancel()
        }}
        className={s.renameField}
      />
      {empty && <FieldError id={errorId}>{t.emptyName}</FieldError>}
    </form>
  )
}
