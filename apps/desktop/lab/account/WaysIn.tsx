import { Brand, BrandMark, Icon } from '@althar/ui/foundations'
import { Button, IconButton, Menu, MenuItem } from '@althar/ui/primitives'
import { SettingGroup, SettingList, SettingRow } from '@althar/ui/setup'

import { type AccountModel, LINKABLE, type LinkKind, type Way } from './account'
import s from './parts.module.css'
import { words } from './words'

/* ---- how you sign in ------------------------------------------------------------- */

/* Google's and Apple's marks, in the ink around them as the kit draws every product's (Simple Icons, CC0). */
const GOOGLE =
  'M12.48 10.92v3.28h7.84c-.24 1.84-.853 3.187-1.787 4.133-1.147 1.147-2.933 2.4-6.053 2.4-4.827 0-8.6-3.893-8.6-8.72s3.773-8.72 8.6-8.72c2.6 0 4.507 1.027 5.907 2.347l2.307-2.307C18.747 1.44 16.133 0 12.48 0 5.867 0 .307 5.387.307 12s5.56 12 12.173 12c3.573 0 6.267-1.173 8.373-3.36 2.16-2.16 2.84-5.213 2.84-7.667 0-.76-.053-1.467-.173-2.053H12.48z'
const APPLE =
  'M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701'

function LinkMark({ kind, size = 16 }: { kind: LinkKind; size?: number }) {
  if (kind === 'github') return <BrandMark brand={Brand.GitHub} size={size} />
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="currentColor" aria-hidden="true" focusable="false">
      <path d={kind === 'google' ? GOOGLE : APPLE} />
    </svg>
  )
}

const wayPicture = (way: Way) =>
  way.kind === 'passkey' || way.kind === 'email'
    ? { glyph: <Icon name={way.kind === 'passkey' ? 'key' : 'mail'} size={14} /> }
    : { mark: <LinkMark kind={way.kind} size={17} /> }

/**
 * The ways into the account, each a row: the passkeys, a code by email (always there, so there is always a way in), the
 * accounts linked. Under them, the accounts that may be linked, each a button that finishes in the browser.
 */
export function WaysIn({ model, title = words.ways }: { model: AccountModel; title?: string }) {
  const { ways, linking } = model.state
  const linkable = LINKABLE.filter((one) => !ways.some((way) => way.kind === one.kind))
  return (
    <SettingGroup
      title={title}
      action={
        <Button size="small" icon="plus" busy={linking === 'passkey-new'} onClick={model.addPasskey}>
          {words.addPasskey}
        </Button>
      }
    >
      <SettingList>
        {ways.map((way) => (
          <SettingRow key={way.id} title={way.title} note={way.note} {...wayPicture(way)} className={s.way}>
            {() =>
              way.kind === 'email' ? null : (
                <Menu
                  label={way.title}
                  align="end"
                  trigger={<IconButton icon="more" label={words.waysMenu(way.title)} size="small" className={s.more} />}
                >
                  <MenuItem tone="danger" quiet onSelect={() => model.unlink(way.id)}>
                    {way.kind === 'passkey' ? words.remove : words.unlink}
                  </MenuItem>
                </Menu>
              )
            }
          </SettingRow>
        ))}
        {linkable.length > 0 && (
          <SettingRow title={words.linkTitle} note={words.linkNote} className={s.fieldRow}>
            {() =>
              linkable.map((one) => (
                <Button key={one.kind} size="small" busy={linking === one.kind} onClick={() => model.link(one.kind)}>
                  <span className={s.linkWith}>
                    <LinkMark kind={one.kind} size={12} />
                    {one.title}
                  </span>
                </Button>
              ))
            }
          </SettingRow>
        )}
      </SettingList>
    </SettingGroup>
  )
}

/* ---- signing out here ----------------------------------------------------------- */

export function SignOutRow({ model }: { model: AccountModel }) {
  return (
    <SettingRow title={words.signedInHere} note={words.keepsWorking} glyph={<Icon name="computer" size={14} />}>
      {() => (
        <Button size="small" icon="signOut" onClick={model.signOut}>
          {words.signOut}
        </Button>
      )}
    </SettingRow>
  )
}

/** On this computer: signed in here, and Sign out. */
export function ThisComputer({ model }: { model: AccountModel }) {
  return (
    <SettingGroup title={words.here}>
      <SettingList>
        <SignOutRow model={model} />
      </SettingList>
    </SettingGroup>
  )
}
