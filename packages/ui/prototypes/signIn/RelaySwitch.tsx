import { SettingList, SettingSwitch } from '../../src/setup/Preferences/Preferences'
import s from './lab.module.css'

/** Signed in, the first thing an account brings, on at once and a press away from off: the relay, free. */
export function RelaySwitch({ on, onChange }: { on: boolean; onChange: (on: boolean) => void }) {
  return (
    <SettingList className={s.relay}>
      <SettingSwitch
        title="Reach this computer from anywhere"
        note="Your phone and other computers reach it through Althar’s relay, encrypted end to end. Free."
        checked={on}
        onChange={onChange}
      />
    </SettingList>
  )
}
