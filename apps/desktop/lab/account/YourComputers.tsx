import { device } from '@althar/ui/device'
import { Icon, type IconName } from '@althar/ui/foundations'
import { Button, Dialog, IconButton, Menu, MenuItem } from '@althar/ui/primitives'
import { SettingGroup, SettingList, SettingRow } from '@althar/ui/setup'

import type { AccountModel, Computer } from './account'
import s from './parts.module.css'
import { words } from './words'

/*
 * The computers linked to the account, this one first: each by its name, whether it is online or when it was last
 * seen, and whether it can be reached from anywhere (its relay, on or off; the relay itself is drawn elsewhere). This
 * one signs out at its end; another is unlinked from its menu, after a word on what that does. Unlinking signs it out
 * and turns its relay off; its projects stay on it.
 */

const GLYPH: Readonly<Record<Computer['kind'], IconName>> = { laptop: 'computer', desktop: 'worker', server: 'home' }

const noteOf = (computer: Computer) =>
  [
    computer.here === true ? device.This : computer.seen === null ? words.online : words.seen(computer.seen),
    computer.relay ? words.reachable : words.ownNetwork,
  ].join(' · ')

export function YourComputers({ model }: { model: AccountModel }) {
  const { computers } = model.state
  return (
    <SettingGroup title={words.computers} note={words.computersNote}>
      <SettingList>
        {computers.map((computer) => (
          <SettingRow
            key={computer.id}
            title={computer.name}
            note={noteOf(computer)}
            glyph={<Icon name={GLYPH[computer.kind]} size={14} />}
            className={s.way}
          >
            {() =>
              computer.here === true ? (
                <Button size="small" icon="signOut" onClick={model.signOut}>
                  {words.signOut}
                </Button>
              ) : (
                <Menu
                  label={computer.name}
                  align="end"
                  trigger={<IconButton icon="more" label={words.computerMenu(computer.name)} size="small" className={s.more} />}
                >
                  <MenuItem icon="unlinked" tone="danger" quiet onSelect={() => model.askUnlinkComputer(computer.id)}>
                    {words.unlinkComputer}
                  </MenuItem>
                </Menu>
              )
            }
          </SettingRow>
        ))}
      </SettingList>
    </SettingGroup>
  )
}

/** Asked once: what unlinking that computer does, and Unlink. */
export function UnlinkDialog({ model }: { model: AccountModel }) {
  const computer = model.state.computers.find((one) => one.id === model.state.unlinking)
  if (computer === undefined) return null
  return (
    <Dialog
      title={words.unlinkAsk(computer.name)}
      description={computer.relay ? words.unlinkRelay : words.unlinkPlain}
      onClose={model.closeUnlinkComputer}
      actions={
        <>
          <Button variant="quiet" onClick={model.closeUnlinkComputer}>
            {words.cancel}
          </Button>
          <Button variant="danger" onClick={() => model.unlinkComputer(computer.id)}>
            {words.unlinkDo}
          </Button>
        </>
      }
    />
  )
}
