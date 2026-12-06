import { Choices } from '../../src/primitives/Choices/Choices'
import s from './lab.module.css'
import { words } from './signIn'

/** The two ways in, as the welcome's own step chooses between them: the kit's choices, stacked, each with what it means. */
export function AccountChoices({ value, onChange }: { value: 'local' | 'account'; onChange: (value: 'local' | 'account') => void }) {
  return (
    <Choices
      label="How you use Althar"
      value={value}
      onChange={onChange}
      className={s.choices}
      options={[
        { value: 'local', title: words.local, note: words.localNote },
        { value: 'account', title: words.choiceSignIn, note: words.choiceSignInNote },
      ]}
    />
  )
}
