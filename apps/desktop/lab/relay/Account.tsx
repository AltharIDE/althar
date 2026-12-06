import { HalftoneMark, Icon } from '@althar/ui/foundations'
import { device } from '@althar/ui/device'
import { Button, Spinner } from '@althar/ui/primitives'
import { SignInEnds } from '@althar/ui/chrome'
import { SettingGroup, SettingList, SettingRow } from '@althar/ui/setup'

import { CodePanel, RelayRow } from './RelayRow'
import { HERE, OTHERS, PERSON, type RelayModel } from './relay'
import s from './parts.module.css'
import l from './lab.module.css'
import { words } from './words'

/*
 * Your account as the account lab's direction B has it (picked 6 December): a card above everything on Settings' side,
 * opening one page with the whole account, your picture large at its head. Here only what the relay touches: who, the
 * relay where direction A keeps it, and your computers, each reachable from anywhere or only on its own network.
 */

const initials = PERSON.name
  .split(/\s+/)
  .map((part) => part[0])
  .join('')

export function Avatar({ size, className }: { size: number; className?: string }) {
  return (
    <span
      className={[s.avatar, className].filter(Boolean).join(' ')}
      style={{ width: size, height: size, fontSize: Math.round(size * 0.38) }}
      aria-hidden="true"
    >
      {initials}
    </span>
  )
}

/** Something on the account wants the person: the relay's key copied, or signed out without choosing to. */
export const wantsYou = (model: RelayModel) =>
  (model.state.account === 'out' && model.state.why !== 'chose') || (model.state.account === 'in' && model.state.relay === 'copied')

/** Who you are, above everything on the side: pressed, the account's page. Signed out, the way in. */
export function AccountCard({ model, current, onOpen }: { model: RelayModel; current: boolean; onOpen: () => void }) {
  const { account, why } = model.state
  const was = account !== 'in' && why !== 'chose'
  const known = account === 'in' || was
  const waiting = account === 'code' && !current
  const line = account === 'in' ? `@${PERSON.handle}` : waiting ? null : was ? words.signedOutCard : words.offerShort
  return (
    <button
      type="button"
      className={[l.card, current && l.cardOpen].filter(Boolean).join(' ')}
      aria-current={current ? 'page' : undefined}
      onClick={onOpen}
    >
      {known ? (
        <Avatar size={36} {...(was ? { className: l.cardWas } : {})} />
      ) : (
        <span className={l.cardMark} aria-hidden="true">
          <HalftoneMark size={20} rise={false} />
        </span>
      )}
      <span className={l.cardWords}>
        <span className={l.cardName}>{known ? PERSON.name : words.offerTitle}</span>
        <span className={l.cardLine}>
          {line ?? (
            <span className={l.cardWaiting}>
              <Spinner size="small" /> {words.waiting}
            </span>
          )}
        </span>
      </span>
      {wantsYou(model) ? <span className={l.cardDot} aria-hidden="true" /> : <Icon name="chevron" size={12} className={l.cardGo} />}
    </button>
  )
}

/** The account's page: who you are; in A, the relay right under; then your computers. Signed out, the way in. */
export function AccountPage({ model, relayHere }: { model: RelayModel; relayHere: boolean }) {
  const { account, why, relay } = model.state
  if (account !== 'in') {
    const code = account === 'code' || account === 'ranOut'
    const was = why !== 'chose'
    return (
      <div className={s.hero}>
        {was ? (
          <Avatar size={80} className={s.heroWas} />
        ) : (
          <span className={s.heroMark} aria-hidden="true">
            <HalftoneMark size={34} rise={false} />
          </span>
        )}
        <div className={s.heroOffer}>
          <h2 className={s.heroTitle}>{code ? words.finish : why === 'chose' ? words.offerTitle : words.why[why]}</h2>
          <p className={s.heroLine}>{code ? words.finishLine : why === 'chose' ? words.offerLine : words.outLine[why]}</p>
          {code ? (
            <CodePanel model={model} />
          ) : (
            <span>
              <Button icon="external" onClick={model.signIn}>
                {was ? words.signInAgain : words.signIn}
              </Button>
            </span>
          )}
        </div>
      </div>
    )
  }
  const reachable = relay !== 'off'
  return (
    <>
      <div className={s.hero}>
        <Avatar size={80} />
        <div className={s.heroWho}>
          <span className={s.heroName}>{PERSON.name}</span>
          <span className={s.heroHandle}>
            @{PERSON.handle} · {PERSON.email}
          </span>
        </div>
      </div>
      {relayHere && (
        <SettingList>
          <RelayRow model={model} />
        </SettingList>
      )}
      <SettingGroup title={words.computers}>
        <SettingList>
          <SettingRow
            title={HERE.name}
            note={relayHere ? device.This : `${device.This} · ${reachable ? words.reachable : words.ownNetwork}`}
            glyph={<Icon name="computer" size={14} />}
          >
            {() => (
              <Button size="small" onClick={() => {}}>
                {words.signOut}
              </Button>
            )}
          </SettingRow>
          {OTHERS.map((one) => (
            <SettingRow
              key={one.id}
              title={one.name}
              note={`${one.seen === null ? words.online : words.seen(one.seen)} · ${one.relay ? words.reachable : words.ownNetwork}`}
              glyph={<Icon name={one.kind === 'server' ? 'home' : 'worker'} size={14} />}
            >
              {() => null}
            </SettingRow>
          ))}
        </SettingList>
      </SettingGroup>
    </>
  )
}

/** Signed out without choosing to, wherever the window is: the bar's one line, as the account lab has it. */
export function SignedOutLine({
  model,
  onSignIn,
  aside,
  onAside,
}: {
  model: RelayModel
  onSignIn: () => void
  aside: boolean
  onAside: () => void
}) {
  const { account, why } = model.state
  if (account !== 'out' || why === 'chose' || aside) return null
  return (
    <SignInEnds
      whose="Althar"
      onSignIn={onSignIn}
      onDismiss={onAside}
      text={{ ended: () => words.barWhy[why], endedShort: words.barShort, signIn: words.signInAgain }}
    />
  )
}
